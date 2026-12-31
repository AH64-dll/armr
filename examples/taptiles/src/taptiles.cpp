// Self-authored NDK application. No Java bytecode, third-party game or recorded
// image.
#include <GLES2/gl2.h>
#include <android/log.h>
#include <cstdarg>
#include <dlfcn.h>
#include <cstdint>
#include <jni.h>

namespace {
constexpr int cols = 3, pixels = 1280, height = 720, size = 160,
              left = (pixels - cols * size) / 2,
              top = (height - cols * size) / 2;
constexpr int first = 0b010111010; // One move from solved on a fresh board.
int lights = first;
enum Color { background, border, lit, lit_highlight, dark, dark_highlight, solved, count };
float palette[count * 3]{};
bool load_palette() {
  void *module = dlopen("libtaptiles_palette.so", RTLD_NOW);
  if (!module) {
    __android_log_print(ANDROID_LOG_ERROR, "taptiles", "palette unavailable");
    return false;
  }
  using Load = int (*)(float *, std::uint32_t);
  auto load = reinterpret_cast<Load>(dlsym(module, "taptiles_palette_v1"));
  const bool copied = load && load(palette, count * 3) == 1;
  const bool closed = dlclose(module) == 0;
  if (copied && closed)
    __android_log_print(ANDROID_LOG_INFO, "taptiles", "native palette loaded");
  return copied && closed;
}
const float *color(Color c) { return palette + 3 * c; }
jobject prefs = nullptr;
jmethodID read_flag = nullptr, edit = nullptr, write_flag = nullptr,
          commit = nullptr;

jboolean read_v(JNIEnv *env, jobject receiver, jmethodID id, ...) {
  va_list ap;
  va_start(ap, id);
  auto value = env->functions->CallBooleanMethodV(env, receiver, id, ap);
  va_end(ap);
  return value;
}
jstring tile_key(JNIEnv *env, int cell) {
  char name[] = "tile0";
  name[4] = static_cast<char>('0' + cell);
  return env->NewStringUTF(name);
}
struct LocalFrame {
  JNIEnv *env;
  ~LocalFrame() { env->PopLocalFrame(nullptr); }
};
bool open_board(JNIEnv *env, jobject context) {
  if (prefs || !load_palette() || env->PushLocalFrame(32) != JNI_OK)
    return false;
  LocalFrame frame{env};
  const auto ctx = env->FindClass("android/content/Context");
  const auto settings = env->FindClass("android/content/SharedPreferences");
  const auto editor =
      env->FindClass("android/content/SharedPreferences$Editor");
  if (!ctx || !settings || !editor || env->ExceptionCheck())
    return false;
  const auto open = env->GetMethodID(
      ctx, "getSharedPreferences",
      "(Ljava/lang/String;I)Landroid/content/SharedPreferences;");
  read_flag =
      env->GetMethodID(settings, "getBoolean", "(Ljava/lang/String;Z)Z");
  edit = env->GetMethodID(settings, "edit",
                          "()Landroid/content/SharedPreferences$Editor;");
  write_flag = env->GetMethodID(
      editor, "putBoolean",
      "(Ljava/lang/String;Z)Landroid/content/SharedPreferences$Editor;");
  commit = env->GetMethodID(editor, "commit", "()Z");
  if (!open || !read_flag || !edit || !write_flag || !commit ||
      env->ExceptionCheck())
    return false;
  const auto name = env->NewStringUTF("lights");
  const auto local = env->CallObjectMethod(context, open, name, 0);
  if (!local || env->ExceptionCheck())
    return false;
  int loaded = 0;
  for (int i = 0; i < 9; ++i) {
    jstring key = tile_key(env, i);
    const jboolean fallback = (first >> i) & 1;
    if (!key || env->ExceptionCheck())
      return false;
    jboolean on;
    if (i % 3 == 0)
      on = env->functions->CallBooleanMethod(env, local, read_flag, key,
                                             static_cast<int>(fallback));
    else if (i % 3 == 1)
      on = read_v(env, local, read_flag, key, static_cast<int>(fallback));
    else {
      jvalue args[2]{};
      args[0].l = key;
      args[1].z = fallback;
      on = env->CallBooleanMethodA(local, read_flag, args);
    }
    if (env->ExceptionCheck())
      return false;
    loaded |= (on != JNI_FALSE) << i;
    env->DeleteLocalRef(key);
  }
  prefs = env->NewGlobalRef(local);
  if (!prefs || env->ExceptionCheck())
    return false;
  lights = loaded;
  __android_log_print(ANDROID_LOG_INFO, "taptiles", "opened board=%d", lights);
  return true;
}
bool move_board(JNIEnv *env, int index) {
  if (index < 0 || index >= 9 || !prefs || env->PushLocalFrame(32) != JNI_OK)
    return false;
  int next = lights;
  const int col = index % 3, row = index / 3;
  const int d[5][2] = {{0, 0}, {0, 1}, {0, -1}, {1, 0}, {-1, 0}};
  for (auto &delta : d) {
    const int c = col + delta[0], r = row + delta[1];
    if (c >= 0 && c < 3 && r >= 0 && r < 3)
      next ^= 1 << (r * 3 + c);
  }
  auto ed = env->CallObjectMethod(prefs, edit);
  bool ok = ed && !env->ExceptionCheck();
  for (int i = 0; i < 9 && ok; ++i) {
    auto k = tile_key(env, i);
    auto result = k ? env->CallObjectMethod(ed, write_flag, k,
                                            static_cast<int>((next >> i) & 1))
                    : nullptr;
    ok = result && !env->ExceptionCheck();
    if (result)
      env->DeleteLocalRef(result);
    if (k)
      env->DeleteLocalRef(k);
  }
  ok = ok && env->CallBooleanMethodA(ed, commit, nullptr) &&
       !env->ExceptionCheck();
  env->PopLocalFrame(nullptr);
  if (ok)
    lights = next;
  __android_log_print(ANDROID_LOG_INFO, "taptiles", "cell=%d saved=%d board=%d",
                      index + 1, ok, lights);
  return ok;
}
void box(int x, int y, int w, int h, Color c) {
  glScissor(x, height - y - h, w, h);
  const auto rgb = color(c);
  glClearColor(rgb[0], rgb[1], rgb[2], 1);
  glClear(GL_COLOR_BUFFER_BIT);
}
} // namespace

extern "C" {
JNIEXPORT jint JNI_OnLoad(JavaVM *, void *) { return JNI_VERSION_1_6; }
JNIEXPORT jint JNICALL Java_dev_armr_taptiles_Game_open(JNIEnv *e, jclass,
                                                        jobject c) {
  return open_board(e, c);
}
JNIEXPORT jint JNICALL Java_dev_armr_taptiles_Game_move(JNIEnv *e, jclass,
                                                        jint cell) {
  return move_board(e, cell);
}
JNIEXPORT jint JNICALL Java_dev_armr_taptiles_Game_tap(JNIEnv *e, jclass,
                                                       jint x, jint y) {
  if (x < left || x >= left + 3 * size || y < top || y >= top + 3 * size)
    return 1;
  return move_board(e, ((y - top) / size) * 3 + (x - left) / size);
}
JNIEXPORT jint JNICALL Java_dev_armr_taptiles_Game_draw(JNIEnv *, jclass) {
  glViewport(0, 0, pixels, height);
  glDisable(GL_SCISSOR_TEST);
  const auto rgb = color(background);
  glClearColor(rgb[0], rgb[1], rgb[2], 1);
  glClear(GL_COLOR_BUFFER_BIT);
  glEnable(GL_SCISSOR_TEST);
  box(left - 8, top - 8, 3 * size + 16, 3 * size + 16, border);
  for (int i = 0; i < 9; ++i) {
    const int x = left + (i % 3) * size + 6, y = top + (i / 3) * size + 6;
    if (lights & (1 << i)) {
      box(x, y, size - 12, size - 12, lit);
      box(x + 8, y + 8, size - 28, 3, lit_highlight);
    } else {
      box(x, y, size - 12, size - 12, dark);
      box(x + 8, y + 8, size - 28, 2, dark_highlight);
    }
  }
  if (lights == 0)
    box(left, top + 3 * size + 29, 3 * size, 6, solved);
  glDisable(GL_SCISSOR_TEST);
  return glGetError() == GL_NO_ERROR;
}
JNIEXPORT void JNICALL Java_dev_armr_taptiles_Game_close(JNIEnv *e, jclass) {
  if (prefs)
    e->DeleteGlobalRef(prefs);
  prefs = nullptr;
  __android_log_print(ANDROID_LOG_INFO, "taptiles", "closed board=%d", lights);
}
}
