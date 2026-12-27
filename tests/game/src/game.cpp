// A small Android game made for testing ARMR. It is built with the Android NDK
// like any other game, so running it covers the whole path a real title takes:
// loading, JNI, libc, C++ runtime, files, threads, OpenGL ES, sound and touch.
//
// Every check prints one line, "CHECK <name> pass|fail", to /data/report.txt.
// tests/game/run.sh reads that file; it also contains "DONE" when the game
// got through its last frame.

#include <GLES2/gl2.h>
#include <SLES/OpenSLES.h>
#include <SLES/OpenSLES_Android.h>
#include <android/log.h>
#include <android/asset_manager.h>
#include <dlfcn.h>
#include <fcntl.h>
#include <jni.h>
#include "play_services_probe.hpp"
#include "bundle_probe.hpp"
#include <link.h>
#include <pthread.h>
#include <semaphore.h>
#include <signal.h>
#include <sys/prctl.h>
#include <sys/mman.h>
#include <sys/stat.h>
#include <time.h>
#include <unistd.h>

#include <algorithm>
#include <atomic>
#include <cerrno>
#include <chrono>
#include <cmath>
#include <condition_variable>
#include <cstdio>
#include <cstdlib>
#include <cstring>
#include <map>
#include <memory>
#include <mutex>
#include <sstream>
#include <stdexcept>
#include <string>
#include <thread>
#include <vector>

#include "context_dir_probe.hpp"
#include "file_constructor_probe.hpp"

namespace {

FILE* report = nullptr;
int failures = 0;

void Check(const char* name, bool ok) {
    if (!ok) ++failures;
    __android_log_print(ok ? ANDROID_LOG_INFO : ANDROID_LOG_ERROR, "armrtest",
                        "CHECK %s %s", name, ok ? "pass" : "fail");
    if (report != nullptr) {
        fprintf(report, "CHECK %s %s\n", name, ok ? "pass" : "fail");
        fflush(report);
    }
}

// A constructor that must run before JNI_OnLoad.
struct Early {
    std::map<std::string, int> values{{"one", 1}, {"two", 2}};
} early;

thread_local int per_thread = 7;

// ---- libc and the C++ runtime ---------------------------------------------

void CheckLibc() {
    char text[128];
    snprintf(text, sizeof(text), "%05d|%-6s|%.3f|%#llx|%g|%zu", 42, "ab",
             3.14159, 0xabcdefULL, 1e-7, sizeof(void*));
    Check("printf", strcmp(text, "00042|ab    |3.142|0xabcdef|1e-07|8") == 0);

    int number = 0;
    float real = 0;
    char word[16] = {};
    Check("scanf", sscanf("12 3.5 hello", "%d %f %15s", &number, &real,
                          word) == 3 &&
                       number == 12 && real == 3.5F &&
                       strcmp(word, "hello") == 0);
    Check("strtod", strtod("0x1.8p3", nullptr) == 12.0 &&
                        strtod("1e400", nullptr) == HUGE_VAL);
    volatile double angle = 0.5;
    const double s = sin(angle), c = cos(angle);
    Check("math", fabs(s * s + c * c - 1) < 1e-15 &&
                      fabs(powf(2.0F, 0.5F) - 1.41421356F) < 1e-6F);

    std::vector<int> values;
    for (int index = 0; index < 5000; ++index)
        values.push_back((index * 7919) % 5003);
    qsort(values.data(), values.size(), sizeof(int),
          [](const void* a, const void* b) {
              return *static_cast<const int*>(a) - *static_cast<const int*>(b);
          });
    Check("qsort", std::is_sorted(values.begin(), values.end()));

    // Large blocks: grow, keep the content, give back.
    char* block = static_cast<char*>(malloc(1 << 20));
    if (block) memset(block, 0x5a, 1 << 20);
    auto* larger = block ? static_cast<char*>(realloc(block, 8 << 20)) : nullptr;
    Check("realloc", larger && larger[0] == 0x5a &&
                         larger[(1 << 20) - 1] == 0x5a);
    free(larger ? larger : block);

    auto* zeros = static_cast<unsigned char*>(calloc(4097, 3));
    Check("calloc", zeros && std::all_of(zeros, zeros + 4097 * 3,
                                         [](unsigned char v) { return v == 0; }));
    if (zeros) zeros[0] = 73;
    volatile size_t too_large = SIZE_MAX - 4095;
    void* resized = zeros ? realloc(zeros, too_large) : nullptr;
    Check("realloc-failure", !resized && zeros && zeros[0] == 73);
    free(resized ? resized : zeros);

    void* aligned = nullptr;
    int status = posix_memalign(&aligned, 4096, 77);
    Check("posix-memalign", status == 0 && aligned &&
                              reinterpret_cast<uintptr_t>(aligned) % 4096 == 0);
    void* previous = aligned;
    volatile size_t invalid_alignment = 24;
    Check("posix-memalign-invalid",
          posix_memalign(&aligned, invalid_alignment, 64) == EINVAL &&
              aligned == previous);
    free(previous);
    void* map = mmap(nullptr, 65536, PROT_READ | PROT_WRITE,
                     MAP_PRIVATE | MAP_ANONYMOUS, -1, 0);
    Check("mmap", map != MAP_FAILED && *static_cast<int*>(map) == 0 &&
                      munmap(map, 65536) == 0);
}

void CheckCpp() {
    Check("static-init", early.values.at("two") == 2);
    bool caught = false;
    try {
        std::vector<int>().at(3) = 1;
    } catch (const std::out_of_range&) {
        caught = true;
    }
    Check("exceptions", caught);
    std::ostringstream stream;
    stream << 1.5 << ' ' << 42 << ' ' << std::string("x");
    Check("iostream", stream.str() == "1.5 42 x");
    struct Base { virtual ~Base() = default; };
    struct Derived : Base {};
    const std::unique_ptr<Base> object = std::make_unique<Derived>();
    Check("rtti", dynamic_cast<Derived*>(object.get()) != nullptr);
    Check("dlsym", dlsym(RTLD_DEFAULT, "malloc") != nullptr);
    void* image = dlopen(nullptr, RTLD_NOW);
    void* entry = image ? dlsym(image, "JNI_OnLoad") : nullptr;
    Dl_info info{};
    Check("dladdr", entry && dladdr(entry, &info) != 0 &&
                        info.dli_fname && info.dli_fbase &&
                        std::strstr(info.dli_fname, "libarmrtest.so"));
    Check("dlclose", image && dlclose(image) == 0);
    (void)dlerror();
    void* missing = dlsym(RTLD_DEFAULT, "armr_absent_test_symbol");
    Check("dlerror", !missing && dlerror() != nullptr && dlerror() == nullptr);
    const int walked = dl_iterate_phdr(
        [](dl_phdr_info* module, size_t size, void*) {
            if (size < 32 || !module->dlpi_name || !module->dlpi_phdr ||
                module->dlpi_phnum == 0) return -1;
            if (!std::strstr(module->dlpi_name, "libarmrtest.so")) return 0;
            return dlsym(RTLD_DEFAULT, "malloc") ? 17 : -2;
        }, nullptr);
    Check("dl-iterate-reentry", walked == 17);
}

void CheckProcess() {
    char buffer[64]{};
    const time_t leap = 951827696;  // 2000-02-29 12:34:56 UTC
    const tm* utc = gmtime(&leap);
    Check("calendar", utc && strftime(buffer, sizeof(buffer), "%F %T", utc) == 19 &&
                          strcmp(buffer, "2000-02-29 12:34:56") == 0);
    tm parsed{};
    char* end = strptime("2024-02-29!", "%F", &parsed);
    Check("calendar-parse", end && *end == '!' && parsed.tm_year == 124 &&
                                  parsed.tm_mon == 1 && parsed.tm_mday == 29);
    const char* key = "ARMR_TEST_GUEST_VALUE";
    const bool seeded = setenv(key, "first", 1) == 0 && setenv(key, "second", 0) == 0;
    const char* value = getenv(key);
    Check("guest-environment", seeded && value && strcmp(value, "first") == 0 &&
                                  unsetenv(key) == 0 && getenv(key) == nullptr);
    sigset_t set{}, old{}, current{};
    const bool blocked = sigemptyset(&set) == 0 && sigaddset(&set, SIGUSR1) == 0 &&
                         pthread_sigmask(SIG_BLOCK, &set, &old) == 0;
    const bool observed = blocked && pthread_sigmask(SIG_BLOCK, nullptr, &current) == 0 &&
                          sigismember(&current, SIGUSR1) == 1;
    const bool restored = blocked && pthread_sigmask(SIG_SETMASK, &old, nullptr) == 0;
    Check("signal-mask", observed && restored && pthread_kill(pthread_self(), 0) == 0);
    char original[16]{};
    Check("thread-name", prctl(PR_GET_NAME, original, 0, 0, 0) == 0 &&
                            pthread_setname_np(pthread_self(), "armr-test") == 0 &&
                            prctl(PR_GET_NAME, buffer, 0, 0, 0) == 0 &&
                            strcmp(buffer, "armr-test") == 0 &&
                            pthread_setname_np(pthread_self(), original) == 0);
}

void CheckThreads() {
    struct RecordExit {
        std::atomic<int>* count;
        ~RecordExit() { ++*count; }
    };
    std::atomic<int> exits{0};
    pthread_key_t key{};
    const bool created = pthread_key_create(&key, nullptr) == 0;
    std::atomic<int> isolated{0};
    int marker = 42;
    const bool assigned = created && pthread_setspecific(key, &marker) == 0;
    std::mutex mutex;
    std::condition_variable changed;
    int turn = 0;
    std::atomic<int> total{0};
    std::vector<std::thread> threads;
    for (int id = 0; id < 4; ++id) {
        threads.emplace_back([&, id] {
            thread_local RecordExit on_exit{&exits};
            if (assigned && !pthread_getspecific(key) &&
                pthread_setspecific(key, &per_thread) == 0 &&
                pthread_getspecific(key) == &per_thread) ++isolated;
            per_thread += id;
            for (int round = 0; round < 50; ++round) {
                std::unique_lock lock(mutex);
                changed.wait(lock, [&] { return turn % 4 == id; });
                ++turn;
                changed.notify_all();
            }
            total += per_thread;
        });
    }
    for (std::thread& thread : threads) thread.join();
    const bool retained = assigned && pthread_getspecific(key) == &marker;
    const bool deleted = created && pthread_key_delete(key) == 0;
    Check("pthread-keys", retained && isolated == 4 && deleted);
    Check("threads", turn == 200);
    Check("thread-local-destructors", exits == 4);
    Check("thread-local", total == 4 * 7 + 6 && per_thread == 7);

    pthread_attr_t attr{};
    void* base = nullptr;
    size_t stack = 0;
    const bool initialized = pthread_attr_init(&attr) == 0;
    const bool configured = initialized && pthread_attr_setstacksize(&attr, 65536) == 0 &&
                            pthread_attr_getstack(&attr, &base, &stack) == 0;
    Check("thread-attributes", configured && stack == 65536 && base == nullptr);
    if (initialized) pthread_attr_destroy(&attr);

    pthread_cond_t condition = PTHREAD_COND_INITIALIZER;
    pthread_mutex_t guard = PTHREAD_MUTEX_INITIALIZER;
    const timespec expired{};
    pthread_mutex_lock(&guard);
    pthread_cond_signal(&condition);
    const int timed = pthread_cond_timedwait(&condition, &guard, &expired);
    const int unlocked = pthread_mutex_unlock(&guard);
    Check("condition-timeout", timed == ETIMEDOUT && unlocked == 0);
    pthread_cond_destroy(&condition);
    pthread_mutex_destroy(&guard);

    sem_t semaphore;
    sem_init(&semaphore, 0, 0);
    timespec deadline{};
    clock_gettime(CLOCK_REALTIME, &deadline);
    deadline.tv_nsec += 20'000'000;
    if (deadline.tv_nsec >= 1'000'000'000) {
        deadline.tv_nsec -= 1'000'000'000;
        ++deadline.tv_sec;
    }
    const auto start = std::chrono::steady_clock::now();
    const int waited = sem_timedwait(&semaphore, &deadline);
    const auto took = std::chrono::steady_clock::now() - start;
    Check("timed-wait", waited == -1 && errno == ETIMEDOUT &&
                            took >= std::chrono::milliseconds(15));
    Check("semaphore-count", sem_trywait(&semaphore) == -1 && errno == EAGAIN &&
                              sem_post(&semaphore) == 0 && sem_wait(&semaphore) == 0 &&
                              sem_trywait(&semaphore) == -1 && errno == EAGAIN);
    sem_destroy(&semaphore);
}

// Private and shared mappings of slot1.bin, and a file mapped over a part of
// a reserved range, as engines do with their asset archives.
void CheckFileMappings() {
    const char* const path = "/data/save/slot1.bin";
    const int file = open(path, O_RDWR);
    const auto map = [file](void* at, size_t size, int protection, int flags) {
        const int source = (flags & MAP_ANONYMOUS) != 0 ? -1 : file;
        void* const got = mmap(at, size, protection, flags, source, 0);
        return got == MAP_FAILED ? nullptr : static_cast<int*>(got);
    };
    int* const copy = map(nullptr, 4000, PROT_READ | PROT_WRITE, MAP_PRIVATE);
    bool ok = copy != nullptr && copy[777] == 777 && copy[1000] == 0;
    if (ok) copy[777] = -1;
    int value = 0;
    ok = ok && pread(file, &value, 4, 4 * 777) == 4 && value == 777;
    Check("mmap-private", ok && munmap(copy, 4000) == 0);

    int* const shared = map(nullptr, 4000, PROT_READ | PROT_WRITE, MAP_SHARED);
    if (shared != nullptr) shared[5] = 555;
    ok = shared != nullptr && msync(shared, 4000, MS_SYNC) == 0 &&
         pread(file, &value, 4, 4 * 5) == 4 && value == 555;
    Check("mmap-shared", ok && munmap(shared, 4000) == 0);

    constexpr size_t kPage = 4096;
    int* const range = map(nullptr, 16 * kPage, PROT_NONE,
                           MAP_PRIVATE | MAP_ANONYMOUS | MAP_NORESERVE);
    int* const middle = range + 4 * kPage / sizeof(int);
    ok = range != nullptr &&
         map(middle, kPage, PROT_READ, MAP_PRIVATE | MAP_FIXED) == middle &&
         middle[777] == 777 && middle[5] == 555;
    Check("mmap-fixed", ok && munmap(range, 16 * kPage) == 0);
    close(file);
}

void CheckFiles() {
    mkdir("/data/save", 0700);
    FILE* file = fopen("/data/save/slot1.bin", "wb");
    bool ok = file != nullptr;
    if (ok) {
        for (int index = 0; index < 1000; ++index)
            ok = ok && fwrite(&index, sizeof(index), 1, file) == 1;
        ok = fclose(file) == 0 && ok;
    }
    const int descriptor = open("/data/save/slot1.bin", O_RDONLY);
    int value = -1;
    struct stat info {};
    ok = ok && descriptor >= 0 && fstat(descriptor, &info) == 0 &&
         info.st_size == 4000 &&
         pread(descriptor, &value, sizeof(value), 4 * 777) == 4 &&
         value == 777;
    if (descriptor >= 0) close(descriptor);
    Check("save-file", ok);
    CheckFileMappings();

    char line[64] = {};
    file = fopen("/app/assets/hello.txt", "r");
    ok = file != nullptr && fgets(line, sizeof(line), file) != nullptr;
    if (file != nullptr) fclose(file);
    Check("asset", ok && strcmp(line, "hello from the package\n") == 0);

    const int packaged = open("/app/assets/hello.txt", O_RDONLY);
    void* view = mmap(nullptr, 4096, PROT_READ | PROT_WRITE, MAP_PRIVATE,
                      packaged, 0);
    if (packaged >= 0) close(packaged);
    ok = view != MAP_FAILED;
    if (ok) {
        auto* bytes = static_cast<char*>(view);
        ok = memcmp(bytes, line, 23) == 0 && bytes[23] == 0 && bytes[4095] == 0;
        bytes[0] = 'X';
        void* replacement = mmap(view, 4096, PROT_READ | PROT_WRITE,
                                 MAP_FIXED | MAP_ANONYMOUS | MAP_PRIVATE, -1, 0);
        ok = ok && replacement == view && bytes[0] == 0 && bytes[1] == 0;
        ok = munmap(view, 4096) == 0 && ok;
    }
    Check("packaged-mapping", ok);

    // Without a Java activity, ARMR adopts the first manager identity.
    AAssetManager* manager = reinterpret_cast<AAssetManager*>(&line);
    AAsset* asset = AAssetManager_open(manager, "hello.txt", AASSET_MODE_STREAMING);
    constexpr char expected[] = "hello from the package\n";
    constexpr off64_t length = sizeof(expected) - 1;
    const void* buffer = nullptr;
    ok = asset && AAsset_getLength64(asset) == length &&
         AAsset_read(asset, line, 5) == 5 && memcmp(line, expected, 5) == 0 &&
         (buffer = AAsset_getBuffer(asset)) != nullptr &&
         memcmp(buffer, expected, length) == 0 &&
         AAsset_getRemainingLength64(asset) == length - 5 &&
         AAsset_seek64(asset, 1, SEEK_END) == -1 &&
         AAsset_seek64(asset, -1, SEEK_END) == length - 1 &&
         AAsset_read(asset, line, 1) == 1 && line[0] == '\n';
    if (asset) AAsset_close(asset);
    Check("ndk-asset", ok);
    asset = AAssetManager_open(manager, "../assets/hello.txt", AASSET_MODE_UNKNOWN);
    Check("ndk-asset-traversal", asset == nullptr);
    if (asset) AAsset_close(asset);
}

// ---- sound ----------------------------------------------------------------

SLObjectItf engine_object, mix_object, player_object;
SLPlayItf play;
SLAndroidSimpleBufferQueueItf queue;
std::atomic<int> buffers_played{0};
int16_t tone[2][882];

void OnBufferDone(SLAndroidSimpleBufferQueueItf done, void*) {
    const int played = ++buffers_played;
    (*done)->Enqueue(done, tone[played % 2], sizeof(tone[0]));
}

bool StartSound() {
    for (int index = 0; index < 1764; ++index)
        tone[index / 882][index % 882] = static_cast<int16_t>(
            6000 * sin(index * 2 * M_PI * 440 / 44100));
    SLEngineItf engine;
    if (slCreateEngine(&engine_object, 0, nullptr, 0, nullptr, nullptr) !=
            SL_RESULT_SUCCESS ||
        (*engine_object)->Realize(engine_object, SL_BOOLEAN_FALSE) !=
            SL_RESULT_SUCCESS ||
        (*engine_object)->GetInterface(engine_object, SL_IID_ENGINE,
                                       &engine) != SL_RESULT_SUCCESS ||
        (*engine)->CreateOutputMix(engine, &mix_object, 0, nullptr, nullptr) !=
            SL_RESULT_SUCCESS ||
        (*mix_object)->Realize(mix_object, SL_BOOLEAN_FALSE) !=
            SL_RESULT_SUCCESS)
        return false;
    SLDataLocator_AndroidSimpleBufferQueue in_place = {
        SL_DATALOCATOR_ANDROIDSIMPLEBUFFERQUEUE, 2};
    SLDataFormat_PCM format = {SL_DATAFORMAT_PCM,
                               1,
                               SL_SAMPLINGRATE_44_1,
                               SL_PCMSAMPLEFORMAT_FIXED_16,
                               SL_PCMSAMPLEFORMAT_FIXED_16,
                               SL_SPEAKER_FRONT_CENTER,
                               SL_BYTEORDER_LITTLEENDIAN};
    SLDataSource source = {&in_place, &format};
    SLDataLocator_OutputMix out_place = {SL_DATALOCATOR_OUTPUTMIX, mix_object};
    SLDataSink sink = {&out_place, nullptr};
    const SLInterfaceID ids[] = {SL_IID_ANDROIDSIMPLEBUFFERQUEUE};
    const SLboolean needed[] = {SL_BOOLEAN_TRUE};
    return (*engine)->CreateAudioPlayer(engine, &player_object, &source, &sink,
                                        1, ids, needed) == SL_RESULT_SUCCESS &&
           (*player_object)->Realize(player_object, SL_BOOLEAN_FALSE) ==
               SL_RESULT_SUCCESS &&
           (*player_object)->GetInterface(player_object, SL_IID_PLAY, &play) ==
               SL_RESULT_SUCCESS &&
           (*player_object)
                   ->GetInterface(player_object,
                                  SL_IID_ANDROIDSIMPLEBUFFERQUEUE, &queue) ==
               SL_RESULT_SUCCESS &&
           (*queue)->RegisterCallback(queue, OnBufferDone, nullptr) ==
               SL_RESULT_SUCCESS &&
           (*queue)->Enqueue(queue, tone[0], sizeof(tone[0])) ==
               SL_RESULT_SUCCESS &&
           (*queue)->Enqueue(queue, tone[1], sizeof(tone[1])) ==
               SL_RESULT_SUCCESS &&
           (*play)->SetPlayState(play, SL_PLAYSTATE_PLAYING) ==
               SL_RESULT_SUCCESS;
}

// ---- drawing --------------------------------------------------------------

int width = 0, height = 0, frame = 0;
GLuint program = 0, vertices = 0, texture = 0;
GLint offset_place = -1, tint_place = -1;
float player_x = 0, player_y = 0;
int touches = 0, keys = 0;

GLuint Compile(GLenum kind, const char* source) {
    const GLuint shader = glCreateShader(kind);
    glShaderSource(shader, 1, &source, nullptr);
    glCompileShader(shader);
    GLint ok = 0;
    glGetShaderiv(shader, GL_COMPILE_STATUS, &ok);
    return ok != 0 ? shader : 0;
}

bool SetUpDrawing() {
    const GLuint vertex = Compile(GL_VERTEX_SHADER, R"(
        attribute vec2 place;
        uniform vec2 offset;
        varying vec2 spot;
        void main() {
            spot = place * 0.5 + 0.5;
            gl_Position = vec4(place * 0.2 + offset, 0.0, 1.0);
        })");
    const GLuint fragment = Compile(GL_FRAGMENT_SHADER, R"(
        precision mediump float;
        varying vec2 spot;
        uniform vec4 tint;
        uniform sampler2D picture;
        void main() { gl_FragColor = texture2D(picture, spot) * tint; })");
    if (vertex == 0 || fragment == 0) return false;
    program = glCreateProgram();
    glAttachShader(program, vertex);
    glAttachShader(program, fragment);
    glBindAttribLocation(program, 0, "place");
    glLinkProgram(program);
    GLint ok = 0;
    glGetProgramiv(program, GL_LINK_STATUS, &ok);
    offset_place = glGetUniformLocation(program, "offset");
    tint_place = glGetUniformLocation(program, "tint");

    const float corners[] = {-1, -1, 1, -1, -1, 1, 1, 1};
    glGenBuffers(1, &vertices);
    glBindBuffer(GL_ARRAY_BUFFER, vertices);
    glBufferData(GL_ARRAY_BUFFER, sizeof(corners), corners, GL_STATIC_DRAW);
    const std::vector<uint8_t> white(16 * 16 * 4, 255);
    glGenTextures(1, &texture);
    glBindTexture(GL_TEXTURE_2D, texture);
    glTexImage2D(GL_TEXTURE_2D, 0, GL_RGBA, 16, 16, 0, GL_RGBA,
                 GL_UNSIGNED_BYTE, white.data());
    glTexParameteri(GL_TEXTURE_2D, GL_TEXTURE_MIN_FILTER, GL_NEAREST);
    return ok != 0 && glGetError() == GL_NO_ERROR;
}

void DrawSquare(float x, float y, float r, float g, float b) {
    glUniform2f(offset_place, x, y);
    glUniform4f(tint_place, r, g, b, 1);
    glDrawArrays(GL_TRIANGLE_STRIP, 0, 4);
}

bool PixelIs(float x, float y, int r, int g, int b) {
    uint8_t pixel[4] = {};
    glReadPixels(static_cast<int>((x + 1) / 2 * width),
                 static_cast<int>((y + 1) / 2 * height), 1, 1, GL_RGBA,
                 GL_UNSIGNED_BYTE, pixel);
    const bool same = abs(pixel[0] - r) < 3 && abs(pixel[1] - g) < 3 &&
                      abs(pixel[2] - b) < 3;
    if (!same)
        __android_log_print(ANDROID_LOG_ERROR, "armrtest",
                            "PIXEL %.2f,%.2f is %d,%d,%d; error %x", x, y,
                            pixel[0], pixel[1], pixel[2], glGetError());
    return same;
}

void JNICALL NativeProbe(JNIEnv*, jclass) {}

void CheckJniNatives(JNIEnv* env) {
    auto type = env->FindClass("dev/armr/testgame/NativeProbe");
    const JNINativeMethod method{"probe", "()V", reinterpret_cast<void*>(NativeProbe)};
    const JNINativeMethod duplicate[]{method, method};
    Check("jni-register", type && env->RegisterNatives(type, &method, 1) == JNI_OK &&
          env->RegisterNatives(type, duplicate, 2) == JNI_ERR &&
          env->RegisterNatives(type, &method, 1) == JNI_OK);
    Check("jni-unregister", type && env->UnregisterNatives(type) == JNI_OK &&
          env->UnregisterNatives(type) == JNI_OK);
    env->DeleteLocalRef(type);
}

void CheckJniMembers(JNIEnv* env) {
    auto one = env->FindClass("dev/armr/testgame/Metadata");
    auto field = env->GetStaticFieldID(one, "count", "I");
    auto method = env->GetMethodID(one, "length", "()J");
    env->DeleteLocalRef(one);
    auto two = env->FindClass("dev/armr/testgame/Metadata");
    auto second = env->GetStaticFieldID(two, "count", "I");
    auto instance = env->GetFieldID(two, "count", "I");
    Check("jni-field-id", field && field == second && instance &&
          instance != field && instance == env->GetFieldID(two, "count", "I"));
    auto overload = env->GetMethodID(two, "length", "(I)J");
    auto class_method = env->GetStaticMethodID(two, "length", "()J");
    Check("jni-method-id", method && method == env->GetMethodID(two, "length", "()J") &&
          overload && overload != method && class_method && class_method != method);
    env->DeleteLocalRef(two);
}

void CheckJniHandles(JNIEnv* env) {
    auto first = env->FindClass("java/lang/String");
    auto other = env->FindClass("java/lang/Object");
    auto global = env->NewGlobalRef(first);
    env->DeleteLocalRef(first);
    auto second = env->FindClass("java/lang/String");
    Check("jni-class-identity", global && second && other &&
          env->IsSameObject(global, second) && !env->IsSameObject(second, other));
    env->DeleteGlobalRef(global);
    env->DeleteLocalRef(second);
    env->DeleteLocalRef(other);

    auto a = env->NewStringUTF("equal");
    auto b = env->NewStringUTF("equal");
    auto alias = env->NewGlobalRef(a);
    auto copy = env->NewLocalRef(alias);
    env->DeleteLocalRef(a);
    Check("jni-alias-identity", alias && copy && b &&
          env->IsSameObject(alias, copy) && !env->IsSameObject(copy, b));
    env->DeleteGlobalRef(alias);
    env->DeleteLocalRef(copy);
    env->DeleteLocalRef(b);
}

void CheckJniObjects(JNIEnv* env) {
    jclass object = env->FindClass("java/lang/Object");
    jlongArray inner = env->NewLongArray(1);
    jlong value = 0x123456789LL;
    env->SetLongArrayRegion(inner, 0, 1, &value);
    jobjectArray outer = env->NewObjectArray(2, object, inner);
    env->DeleteLocalRef(inner);
    env->SetObjectArrayElement(outer, 0, nullptr);
    auto child = static_cast<jlongArray>(env->GetObjectArrayElement(outer, 1));
    env->SetObjectArrayElement(outer, 1, nullptr);
    jlong actual = 0;
    if (child) env->GetLongArrayRegion(child, 0, 1, &actual);
    Check("jni-nested-array", actual == value && env->GetArrayLength(outer) == 2 &&
          !env->GetObjectArrayElement(outer, 0));
    env->DeleteLocalRef(child);
    jstring item = env->NewStringUTF("inside");
    env->SetObjectArrayElement(outer, 0, item);
    auto alias = static_cast<jobjectArray>(env->NewGlobalRef(outer));
    env->DeleteLocalRef(item);
    env->DeleteLocalRef(outer);
    auto copy = static_cast<jstring>(env->GetObjectArrayElement(alias, 0));
    env->DeleteGlobalRef(alias);
    const char* bytes = copy ? env->GetStringUTFChars(copy, nullptr) : nullptr;
    Check("jni-object-array-alias", bytes && strcmp(bytes, "inside") == 0);
    if (bytes) env->ReleaseStringUTFChars(copy, bytes);
    env->DeleteLocalRef(copy);
    env->DeleteLocalRef(object);
}

void CheckJniLocals(JNIEnv* env) {
    bool pushed = env->PushLocalFrame(2) == JNI_OK;
    jstring saved = nullptr;
    if (pushed) {
        env->NewStringUTF("temporary");
        if (env->PushLocalFrame(1) == JNI_OK) {
            auto child = env->NewStringUTF("keep");
            saved = static_cast<jstring>(env->PopLocalFrame(child));
        }
        saved = static_cast<jstring>(env->PopLocalFrame(saved));
    }
    Check("jni-nested-frames", saved && env->GetStringLength(saved) == 4);
    if (saved) env->DeleteLocalRef(saved);

    auto type = env->FindClass("java/lang/IllegalStateException");
    const bool thrown = type && env->ThrowNew(type, "armr-test") == JNI_OK;
    const bool pending = env->ExceptionCheck();
    auto first = env->ExceptionOccurred();
    auto second = env->ExceptionOccurred();
    if (first) env->DeleteLocalRef(first);
    const bool retained = env->ExceptionCheck();
    env->ExceptionClear();
    const bool cleared = !env->ExceptionCheck();
    Check("jni-exception-alias", thrown && pending && first && second &&
          first != second && retained && cleared && env->IsInstanceOf(second, type));
    if (second) env->DeleteLocalRef(second);
    if (type) env->DeleteLocalRef(type);
}

void CheckJniArrays(JNIEnv* env) {
    armr_testgame::CheckFileConstructors(env, Check);
    armr_testgame::CheckMountedFiles(env, Check);
    // One element beyond the old fixed 1 MiB critical scratch buffer.
    constexpr jsize length = 131073;
    jlongArray numbers = env->NewLongArray(length);
    const jlong seed = 0x123456789LL;
    if (numbers) env->SetLongArrayRegion(numbers, length - 1, 1, &seed);
    jboolean flags[4] = {JNI_FALSE, 7, 8, 9};
    auto* copy = numbers ? static_cast<jlong*>(
        env->GetPrimitiveArrayCritical(numbers, flags)) : nullptr;
    const bool read = copy && copy[length - 1] == seed;
    if (copy) {
        copy[length - 1] = seed + 1;
        env->ReleasePrimitiveArrayCritical(numbers, copy, 0);
    }
    jlong updated = 0;
    if (numbers) env->GetLongArrayRegion(numbers, length - 1, 1, &updated);
    Check("jni-critical-long", read && updated == seed + 1);
    Check("jni-copy-flag-width", flags[0] == JNI_TRUE && flags[1] == 7 &&
          flags[2] == 8 && flags[3] == 9);
    if (numbers) env->DeleteLocalRef(numbers);

    jintArray ints = env->NewIntArray(3);
    auto alias = ints ? static_cast<jintArray>(env->NewGlobalRef(ints)) : nullptr;
    jint* values = ints ? env->GetIntArrayElements(ints, nullptr) : nullptr;
    if (values) {
        values[1] = 17;
        env->ReleaseIntArrayElements(ints, values, JNI_COMMIT);
        values[1] = 99;
        env->ReleaseIntArrayElements(alias ? alias : ints, values, JNI_ABORT);
    }
    jint observed = 0;
    if (alias) env->GetIntArrayRegion(alias, 1, 1, &observed);
    Check("jni-commit-abort-alias", observed == 17);
    if (alias) env->DeleteGlobalRef(alias);
    if (ints) env->DeleteLocalRef(ints);
}

void CheckInputDevice(JNIEnv* env) {
    auto cls = env->FindClass("android/view/InputDevice");
    auto ids_method = env->GetStaticMethodID(cls, "getDeviceIds", "()[I");
    auto get = env->GetStaticMethodID(cls, "getDevice", "(I)Landroid/view/InputDevice;");
    auto ids = static_cast<jintArray>(env->CallStaticObjectMethod(cls, ids_method));
    jint id = -1;
    if (ids && env->GetArrayLength(ids) == 1)
        env->GetIntArrayRegion(ids, 0, 1, &id);
    auto device = env->CallStaticObjectMethod(cls, get, id);
    auto get_id = env->GetMethodID(cls, "getId", "()I");
    auto supports = env->GetMethodID(cls, "supportsSource", "(I)Z");
    Check("jni-input-device", device && id > 0 &&
          env->CallIntMethod(device, get_id) == id &&
          env->CallBooleanMethod(device, supports, 0x1002) &&
          !env->CallBooleanMethod(device, supports, 0x2002) &&
          !env->CallStaticObjectMethod(cls, get, id + 1));
    auto range = env->GetMethodID(cls, "getMotionRange",
        "(II)Landroid/view/InputDevice$MotionRange;");
    auto x = env->CallObjectMethod(device, range, 0, 0x1002);
    auto y = env->CallObjectMethod(device, range, 1, 0x1002);
    Check("jni-input-unsupported", !env->CallObjectMethod(device, range, 0, 0x2002) &&
          !env->CallObjectMethod(device, range, 99, 0x1002));
    env->DeleteLocalRef(device);
    auto ranges = env->FindClass("android/view/InputDevice$MotionRange");
    auto axis = env->GetMethodID(ranges, "getAxis", "()I");
    auto span = env->GetMethodID(ranges, "getRange", "()F");
    Check("jni-input-ranges", x && y && env->CallIntMethod(x, axis) == 0 &&
          env->CallIntMethod(y, axis) == 1 &&
          env->CallFloatMethod(x, span) == 1280.0f &&
          env->CallFloatMethod(y, span) == 720.0f);
    env->DeleteLocalRef(x);
    env->DeleteLocalRef(y);
    env->DeleteLocalRef(ranges);
    env->DeleteLocalRef(ids);
    env->DeleteLocalRef(cls);
}

void CheckJniText(JNIEnv* env) {
    const jchar units[] = {0x41, 0, 0xd83d, 0xde00, 0xd800};
    const unsigned char encoded[] = {0x41, 0xc0, 0x80, 0xed, 0xa0, 0xbd,
                                     0xed, 0xb8, 0x80, 0xed, 0xa0, 0x80, 0};
    jstring value = env->NewString(units, 5);
    const char* bytes = value ? env->GetStringUTFChars(value, nullptr) : nullptr;
    Check("jni-modified-utf8", bytes && env->GetStringLength(value) == 5 &&
          env->GetStringUTFLength(value) == 12 &&
          memcmp(bytes, encoded, sizeof(encoded)) == 0);
    jboolean flags[] = {JNI_FALSE, 0x55};
    auto alias = static_cast<jstring>(env->NewGlobalRef(value));
    const jchar* copy = alias ? env->GetStringChars(alias, flags) : nullptr;
    Check("jni-string-alias", copy && flags[0] == JNI_TRUE && flags[1] == 0x55 &&
          memcmp(copy, units, sizeof(units)) == 0);
    auto cls = env->FindClass("java/lang/String");
    auto length = env->GetMethodID(cls, "length", "()I");
    auto equals = env->GetMethodID(cls, "equals", "(Ljava/lang/Object;)Z");
    auto hash = env->GetMethodID(cls, "hashCode", "()I");
    auto empty = env->GetMethodID(cls, "isEmpty", "()Z");
    auto duplicate = env->NewString(units, 5);
    auto blank = env->NewStringUTF("");
    unsigned expected = 0;
    for (auto unit : units) expected = expected * 31 + unit;
    Check("jni-string-methods", length && equals && hash && empty && duplicate &&
          blank && env->CallIntMethod(alias, length) == 5 &&
          static_cast<unsigned>(env->CallIntMethod(value, hash)) == expected &&
          env->CallBooleanMethod(value, equals, duplicate) &&
          !env->CallBooleanMethod(value, equals, blank) &&
          !env->CallBooleanMethod(value, equals, cls) &&
          env->CallBooleanMethod(blank, empty));
    env->DeleteLocalRef(blank);
    env->DeleteLocalRef(duplicate);
    env->DeleteLocalRef(cls);
    if (copy) env->ReleaseStringChars(value, copy);
    if (bytes) env->ReleaseStringUTFChars(alias ? alias : value, bytes);
    if (alias) env->DeleteGlobalRef(alias);
    if (value) env->DeleteLocalRef(value);

    jchar wide[4096];
    for (auto& ch : wide) ch = 0x4e2d;
    value = env->NewString(wide, 4096);
    const jchar* text = value ? env->GetStringChars(value, nullptr) : nullptr;
    Check("jni-utf16-capacity", text && env->GetStringLength(value) == 4096 &&
          env->GetStringUTFLength(value) == 12288 &&
          memcmp(wide, text, sizeof(wide)) == 0);
    if (text) env->ReleaseStringChars(value, text);
    if (value) env->DeleteLocalRef(value);
}

void CheckJniFields(JNIEnv* env) {
    const auto check_int = [env](const char* cls, const char* name, jint expected) {
        jclass type = env->FindClass(cls);
        if (!type) return false;
        jfieldID field = env->GetStaticFieldID(type, name, "I");
        const bool ok = field && env->GetStaticIntField(type, field) == expected;
        env->DeleteLocalRef(type);
        return ok;
    };
    Check("jni-audio-flags",
          check_int("android/media/AudioManager", "GET_DEVICES_INPUTS", 1) &&
          check_int("android/media/AudioManager", "GET_DEVICES_OUTPUTS", 2) &&
          check_int("android/media/AudioDeviceInfo", "TYPE_WIRED_HEADSET", 3) &&
          check_int("android/media/AudioDeviceInfo", "TYPE_WIRED_HEADPHONES", 4));
    Check("jni-signed-field",
          check_int("android/content/pm/ActivityInfo",
                    "SCREEN_ORIENTATION_UNSPECIFIED", -1));
    jclass context = env->FindClass("android/content/Context");
    jfieldID token = context ? env->GetStaticFieldID(
        context, "TELEPHONY_SERVICE", "Ljava/lang/String;") : nullptr;
    auto service = token ? static_cast<jstring>(
        env->GetStaticObjectField(context, token)) : nullptr;
    const char* text = service ? env->GetStringUTFChars(service, nullptr) : nullptr;
    Check("jni-context-service", text && strcmp(text, "phone") == 0);
    if (text) env->ReleaseStringUTFChars(service, text);
    if (service) env->DeleteLocalRef(service);
    if (context) env->DeleteLocalRef(context);
}

}  // namespace

extern "C" {

JNIEXPORT void JNICALL Java_dev_armr_testgame_Game_checkOfflineFormError(
    JNIEnv* env, jclass, jobject error) {
    Check("jni-offline-consent-error-details", CheckOfflineFormError(env, error));
}


JNIEXPORT jint JNI_OnLoad(JavaVM* vm, void*) {
    JNIEnv* env = nullptr;
    if (vm->GetEnv(reinterpret_cast<void**>(&env), JNI_VERSION_1_6) != JNI_OK)
        return JNI_ERR;
    return JNI_VERSION_1_6;
}

JNIEXPORT void JNICALL Java_dev_armr_testgame_Game_create(JNIEnv* env, jclass,
                                                          jstring data_dir) {
    const char* path = env->GetStringUTFChars(data_dir, nullptr);
    report = fopen((std::string(path) + "/report.txt").c_str(), "w");
    env->ReleaseStringUTFChars(data_dir, path);
    Check("jni-string", report != nullptr);
    CheckJniFields(env);
    CheckJniText(env);
    CheckInputDevice(env);
    CheckJniArrays(env);
    CheckJniLocals(env);
    CheckJniHandles(env);
    CheckJniMembers(env);
    CheckJniNatives(env);
    CheckJniObjects(env);
    CheckLibc();
    CheckProcess();
    CheckCpp();
    CheckThreads();
    CheckFiles();
    Check("sound-start", StartSound());
}

// Exercise both AAPCS64 argument banks and interleaved stack spills.
JNIEXPORT jlong JNICALL armr_test_arguments(
    JNIEnv* env, jlong a, jdouble b, jlong c, jfloat d, jlong e, jdouble f,
    jlong g, jfloat h, jlong i, jdouble j, jlong k, jfloat l, jlong m,
    jdouble n, jlong o, jfloat p, jdouble q, jlong r, jfloat s) {
    const bool ok = env && a == 1 && b == 2.5 && c == 3 && d == 4.5f &&
                    e == 5 && f == 6.5 && g == 7 && h == 8.5f &&
                    i == 9 && j == 10.5 && k == 11 && l == 12.5f &&
                    m == 13 && n == 14.5 && o == 15 && p == 16.5f &&
                    q == 17.5 && r == 18 && s == 19.5f;
    Check("mixed-register-stack-call", ok);
    return ok ? 42 : 0;
}

JNIEXPORT void JNICALL Java_dev_armr_testgame_Game_checkPreferences(
    JNIEnv* env, jclass, jobject context) {
    CheckOfflineAvailability(env, context, Check);
    CheckBundleScalars(env, Check);
    CheckIntentExtras(env, Check);
    if (env->PushLocalFrame(32) != JNI_OK) {
        Check("jni-preferences-frame", false);
        return;
    }
    auto cls = env->FindClass("android/content/Context");
    auto prefs = env->FindClass("android/content/SharedPreferences");
    auto editor = env->FindClass("android/content/SharedPreferences$Editor");
    auto open = env->GetMethodID(cls, "getSharedPreferences",
        "(Ljava/lang/String;I)Landroid/content/SharedPreferences;");
    auto edit = env->GetMethodID(prefs, "edit", "()Landroid/content/SharedPreferences$Editor;");
    auto contains = env->GetMethodID(prefs, "contains", "(Ljava/lang/String;)Z");
    auto getInt = env->GetMethodID(prefs, "getInt", "(Ljava/lang/String;I)I");
    auto getLong = env->GetMethodID(prefs, "getLong", "(Ljava/lang/String;J)J");
    auto getString = env->GetMethodID(prefs, "getString",
        "(Ljava/lang/String;Ljava/lang/String;)Ljava/lang/String;");
    auto putInt = env->GetMethodID(editor, "putInt",
        "(Ljava/lang/String;I)Landroid/content/SharedPreferences$Editor;");
    auto putLong = env->GetMethodID(editor, "putLong",
        "(Ljava/lang/String;J)Landroid/content/SharedPreferences$Editor;");
    auto putString = env->GetMethodID(editor, "putString",
        "(Ljava/lang/String;Ljava/lang/String;)Landroid/content/SharedPreferences$Editor;");
    auto clear = env->GetMethodID(editor, "clear", "()Landroid/content/SharedPreferences$Editor;");
    auto apply = env->GetMethodID(editor, "apply", "()V");
    auto commit = env->GetMethodID(editor, "commit", "()Z");
    auto file = env->NewStringUTF("first");
    auto key = env->NewStringUTF("key");
    auto other = env->NewStringUTF("other");
    auto first = env->CallObjectMethod(context, open, file, 0);
    auto second = env->CallObjectMethod(context, open, other, 0);
    auto a = env->CallObjectMethod(first, edit);
    auto b = env->CallObjectMethod(first, edit);
    auto chained = env->CallObjectMethod(a, putInt, key, -42);
    env->CallObjectMethod(b, putString, key, other);
    Check("jni-preferences-pending", env->IsSameObject(a, chained) &&
          !env->CallBooleanMethod(first, contains, key) &&
          env->CallIntMethod(first, getInt, key, 71) == 71);
    env->CallVoidMethod(a, apply);
    Check("jni-preferences-apply", env->CallIntMethod(first, getInt, key, 0) == -42 &&
          !env->CallBooleanMethod(second, contains, key));
    auto ok = env->CallBooleanMethod(b, commit);
    auto stored = static_cast<jstring>(env->CallObjectMethod(first, getString, key, nullptr));
    const char* text = stored ? env->GetStringUTFChars(stored, nullptr) : nullptr;
    Check("jni-preferences-commit", ok && text && strcmp(text, "other") == 0);
    if (text) env->ReleaseStringUTFChars(stored, text);
    constexpr jlong number = 0x123456789aLL;
    env->CallObjectMethod(a, putLong, other, number);
    env->CallObjectMethod(a, clear);
    env->CallVoidMethod(a, apply);
    Check("jni-preferences-clear", !env->CallBooleanMethod(first, contains, key) &&
          env->CallLongMethod(first, getLong, other, jlong{0}) == number);
    env->CallObjectMethod(a, putString, other, nullptr);
    env->CallVoidMethod(a, apply);
    Check("jni-preferences-remove", !env->CallBooleanMethod(first, contains, other));
    env->PopLocalFrame(nullptr);
    armr_testgame::CheckContextDirs(env, context, Check);
}

// Exercise File values that originate in an actual guest Context rather than
// synthetic host paths. Walk every component and require null above '/'.
JNIEXPORT void JNICALL Java_dev_armr_testgame_Game_checkFilePath(
    JNIEnv* env, jclass, jobject context) {
    if (env->PushLocalFrame(64) != JNI_OK) {
        Check("jni-file-frame", false);
        return;
    }
    auto cls = env->FindClass("android/content/Context");
    auto f = env->FindClass("java/io/File");
    if (!cls || !f) {
        Check("jni-file-classes", false);
        env->PopLocalFrame(nullptr);
        return;
    }
    auto files = env->GetMethodID(cls, "getFilesDir", "()Ljava/io/File;");
    auto name = env->GetMethodID(f, "getName", "()Ljava/lang/String;");
    auto path = env->GetMethodID(f, "getPath", "()Ljava/lang/String;");
    auto absolute = env->GetMethodID(f, "isAbsolute", "()Z");
    auto parent = env->GetMethodID(f, "getParentFile", "()Ljava/io/File;");
    if (!files || !name || !path || !absolute || !parent) {
        Check("jni-file-members", false);
        env->PopLocalFrame(nullptr);
        return;
    }
    auto file = env->CallObjectMethod(context, files);
    const auto text = [env](jobject obj, jmethodID id, std::string& out) {
        if (!obj) return false;
        auto str = static_cast<jstring>(env->CallObjectMethod(obj, id));
        if (!str) return false;
        auto bytes = env->GetStringUTFChars(str, nullptr);
        if (!bytes) return false;
        out.assign(bytes);
        env->ReleaseStringUTFChars(str, bytes);
        env->DeleteLocalRef(str);
        return true;
    };
    std::string expected, last;
    bool ok = text(file, path, expected) && text(file, name, last) &&
              last == "files" && !expected.empty() && expected.front() == '/' &&
              env->CallBooleanMethod(file, absolute) == JNI_TRUE;
    Check("jni-file-context-directory", ok);
    // Count down from the input path rather than trusting a possibly cycling
    // guest reference. No host directory is opened or inspected in this test.
    const auto bound = expected.size() + 1;
    bool root = false;
    for (std::size_t i = 0; ok && i < bound; ++i) {
        auto next = env->CallObjectMethod(file, parent);
        if (expected == "/") {
            root = next == nullptr;
            break;
        }
        const auto slash = expected.rfind('/');
        if (slash == std::string::npos) { ok = false; break; }
        expected.resize(slash == 0 ? 1 : slash);
        std::string actual;
        ok = text(next, path, actual) && actual == expected;
        env->DeleteLocalRef(file);
        file = next;
    }
    Check("jni-file-parents-through-root", ok && root);
    env->PopLocalFrame(nullptr);
}

JNIEXPORT void JNICALL Java_dev_armr_testgame_Game_checkMotion(
    JNIEnv* env, jclass, jobject event) {
    auto cls = env->FindClass("android/view/MotionEvent");
    auto obtain = env->GetStaticMethodID(cls, "obtain",
        "(Landroid/view/MotionEvent;)Landroid/view/MotionEvent;");
    auto x = env->GetMethodID(cls, "getX", "()F");
    auto y = env->GetMethodID(cls, "getY", "(I)F");
    auto action = env->GetMethodID(cls, "getActionMasked", "()I");
    auto time = env->GetMethodID(cls, "getEventTime", "()J");
    auto source = env->GetMethodID(cls, "isFromSource", "(I)Z");
    auto copy = obtain ? env->CallStaticObjectMethod(cls, obtain, event) : nullptr;
    Check("jni-motion-copy", copy && !env->IsSameObject(event, copy));
    env->DeleteLocalRef(event);
    Check("jni-motion-data", copy && x && y && action && time && source &&
          env->CallFloatMethod(copy, x) == 12.25f &&
          env->CallFloatMethod(copy, y, 0) == 36.5f &&
          env->CallIntMethod(copy, action) == 2 &&
          env->CallLongMethod(copy, time) == 12345678901LL &&
          env->CallBooleanMethod(copy, source, 0x1002) &&
          !env->CallBooleanMethod(copy, source, 0x2002));
    if (copy) env->DeleteLocalRef(copy);
    env->DeleteLocalRef(cls);
}

JNIEXPORT void JNICALL Java_dev_armr_testgame_Game_checkFramework(
    JNIEnv* env, jclass, jobject file, jobject volume, jobject intent) {
    auto longs = env->FindClass("java/lang/Long");
    auto box = env->GetStaticMethodID(longs, "valueOf", "(J)Ljava/lang/Long;");
    auto unbox = env->GetMethodID(longs, "longValue", "()J");
    auto narrow = env->GetMethodID(longs, "intValue", "()I");
    const jlong n = -0x100000003LL;
    auto value = env->CallStaticObjectMethod(longs, box, n);
    Check("jni-boxed-long", value && env->CallLongMethod(value, unbox) == n &&
          env->CallIntMethod(value, narrow) == -3);

    auto ints = env->FindClass("java/lang/Integer");
    auto integer = env->CallStaticObjectMethod(
        ints, env->GetStaticMethodID(ints, "valueOf", "(I)Ljava/lang/Integer;"), -57);
    auto decimal = static_cast<jstring>(env->CallObjectMethod(
        integer, env->GetMethodID(ints, "toString", "()Ljava/lang/String;")));
    const char* digits = decimal ? env->GetStringUTFChars(decimal, nullptr) : nullptr;
    Check("jni-boxed-int", digits && strcmp(digits, "-57") == 0 &&
          env->CallLongMethod(integer, env->GetMethodID(ints, "longValue", "()J")) == -57);
    if (digits) env->ReleaseStringUTFChars(decimal, digits);

    auto uri = env->FindClass("android/net/Uri");
    auto encode = env->GetStaticMethodID(uri, "encode",
        "(Ljava/lang/String;Ljava/lang/String;)Ljava/lang/String;");
    const jchar units[] = {0, 0xd83d, 0xde00, '/', ' ', '%'};
    auto encoded = static_cast<jstring>(env->CallStaticObjectMethod(
        uri, encode, env->NewString(units, 6), env->NewStringUTF("/")));
    const char* bytes = encoded ? env->GetStringUTFChars(encoded, nullptr) : nullptr;
    Check("jni-uri-utf8", bytes && strcmp(bytes, "%00%F0%9F%98%80/%20%25") == 0);
    if (bytes) env->ReleaseStringUTFChars(encoded, bytes);

    const auto read = [env](jobject object, const char* name) {
        auto cls = env->GetObjectClass(object);
        auto id = env->GetMethodID(cls, name, "()J");
        return env->CallLongMethod(object, id);
    };
    const jlong total = read(file, "getTotalSpace");
    const jlong size = read(volume, "getBlockSizeLong");
    const jlong blocks = read(volume, "getBlockCountLong");
    Check("jni-volume", total > 0 && size > 0 && blocks == total / size &&
          read(volume, "getTotalBytes") == total &&
          read(file, "getUsableSpace") <= total);

    auto cls = env->GetObjectClass(intent);
    auto key = env->NewStringUTF("absent");
    auto get_int = env->GetMethodID(cls, "getIntExtra", "(Ljava/lang/String;I)I");
    auto get_long = env->GetMethodID(cls, "getLongExtra", "(Ljava/lang/String;J)J");
    auto get_bool = env->GetMethodID(cls, "getBooleanExtra", "(Ljava/lang/String;Z)Z");
    Check("jni-intent-defaults", env->CallIntMethod(intent, get_int, key, -1) == -1 &&
          env->CallLongMethod(intent, get_long, key, n) == n &&
          env->CallBooleanMethod(intent, get_bool, key, JNI_TRUE) == JNI_TRUE);
}

JNIEXPORT void JNICALL Java_dev_armr_testgame_Game_checkBuilder(
    JNIEnv* env, jclass, jobject builder) {
    auto cls = env->GetObjectClass(builder);
    auto append = env->GetMethodID(cls, "append", "(C)Ljava/lang/StringBuilder;");
    auto append_text = env->GetMethodID(
        cls, "append", "(Ljava/lang/String;)Ljava/lang/StringBuilder;");
    auto as_string = env->GetMethodID(cls, "toString", "()Ljava/lang/String;");
    auto array = env->NewObjectArray(1, cls, builder);
    auto alias = env->NewGlobalRef(builder);
    env->CallObjectMethod(alias, append, 0x20ac);
    env->CallObjectMethod(builder, append, 0);
    auto empty = env->NewStringUTF("");
    env->CallObjectMethod(alias, append_text, empty);
    const auto check = [&](jobject receiver) {
        auto text = static_cast<jstring>(env->CallObjectMethod(receiver, as_string));
        const jchar* units = text ? env->GetStringChars(text, nullptr) : nullptr;
        const bool ok = units && env->GetStringLength(text) == 2 &&
                        units[0] == 0x20ac && units[1] == 0;
        if (units) env->ReleaseStringChars(text, units);
        if (text) env->DeleteLocalRef(text);
        return ok;
    };
    Check("jni-builder-alias", check(builder) && check(alias));
    env->DeleteLocalRef(builder);
    env->DeleteGlobalRef(alias);
    auto recovered = env->GetObjectArrayElement(array, 0);
    env->DeleteLocalRef(array);
    Check("jni-builder-array", recovered && check(recovered));
    env->DeleteLocalRef(recovered);
    env->DeleteLocalRef(empty);
    env->DeleteLocalRef(cls);
}

JNIEXPORT void JNICALL Java_dev_armr_testgame_Game_checkMetadata(
    JNIEnv* env, jclass, jobject target) {
    jclass cls = env->GetObjectClass(target);
    auto length = env->GetMethodID(cls, "length", "()J");
    Check("jni-mounted-size", length && env->CallLongMethod(target, length) == 23);
    auto describe = env->GetMethodID(
        cls, "describe", "(Ljava/lang/String;[J)Ljava/lang/String;");
    jlongArray output = env->NewLongArray(3);
    jlong values[] = {0, 0, 99};
    env->SetLongArrayRegion(output, 0, 3, values);
    auto name = static_cast<jstring>(env->CallObjectMethod(
        target, describe, env->NewStringUTF("key"), output));
    env->GetLongArrayRegion(output, 0, 3, values);
    const char* text = name ? env->GetStringUTFChars(name, nullptr) : nullptr;
    Check("jni-script-array", text && strcmp(text, "hello") == 0 &&
          values[0] == 23 && values[1] == 7 && values[2] == 99);
    if (text) env->ReleaseStringUTFChars(name, text);
}

JNIEXPORT void JNICALL Java_dev_armr_testgame_Game_resize(JNIEnv*, jclass,
                                                          jint w, jint h) {
    width = w;
    height = h;
    Check("shaders", SetUpDrawing());
}

JNIEXPORT void JNICALL Java_dev_armr_testgame_Game_touch(JNIEnv*, jclass,
                                                         jint action, jint x,
                                                         jint y) {
    ++touches;
    player_x = 2.0F * x / width - 1;
    player_y = 1 - 2.0F * y / height;
    __android_log_print(ANDROID_LOG_INFO, "armrtest", "TOUCH %d %d %d", action,
                        x, y);
}

JNIEXPORT void JNICALL Java_dev_armr_testgame_Game_key(JNIEnv*, jclass, jint) {
    ++keys;
}

JNIEXPORT void JNICALL Java_dev_armr_testgame_Game_draw(JNIEnv*, jclass) {
    ++frame;
    glViewport(0, 0, width, height);
    glClearColor(0.0F, 0.2F, 0.4F, 1);
    glClear(GL_COLOR_BUFFER_BIT);
    glUseProgram(program);
    glBindTexture(GL_TEXTURE_2D, texture);
    glBindBuffer(GL_ARRAY_BUFFER, vertices);
    glEnableVertexAttribArray(0);
    glVertexAttribPointer(0, 2, GL_FLOAT, GL_FALSE, 0, nullptr);
    DrawSquare(0.7F * sinf(frame * 0.05F), 0.7F, 1, 0.6F, 0);
    DrawSquare(player_x, player_y, 0, 1, 0);
    if (frame == 2) {
        Check("draw", PixelIs(player_x, player_y, 0, 255, 0) &&
                          PixelIs(-0.95F, -0.95F, 0, 51, 102) &&
                          glGetError() == GL_NO_ERROR);
    }
}

// The last call: what only shows after running for a while.
JNIEXPORT jint JNICALL Java_dev_armr_testgame_Game_finish(JNIEnv*, jclass) {
    Check("touch", touches >= 2 && PixelIs(player_x, player_y, 0, 255, 0));
    Check("sound-plays", buffers_played > 10);
    if (play != nullptr) (*play)->SetPlayState(play, SL_PLAYSTATE_STOPPED);
    if (player_object != nullptr) (*player_object)->Destroy(player_object);
    if (mix_object != nullptr) (*mix_object)->Destroy(mix_object);
    if (engine_object != nullptr) (*engine_object)->Destroy(engine_object);
    fprintf(report, "FRAMES %d TOUCHES %d KEYS %d SOUND %d\nDONE\n", frame,
            touches, keys, buffers_played.load());
    fclose(report);
    report = nullptr;
    return failures;
}

}  // extern "C"
