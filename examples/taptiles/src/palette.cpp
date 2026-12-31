// Optional native module shipped inside our own Tap Tiles APK. The app copies
// the actual dynamically loaded palette before closing the guest dlopen handle.
#include <cstdint>

extern "C" __attribute__((visibility("default"))) int
taptiles_palette_v1(float* rgba, std::uint32_t count) {
    constexpr float rgb[] = {
        .06f,.09f,.13f,    // Background
        .13f,.18f,.24f,    // Board border
        .97f,.66f,.20f,    // Lit tile
        1.0f,.83f,.47f,    // Lit highlight
        .12f,.21f,.28f,    // Inactive tile
        .17f,.28f,.35f,    // Inactive highlight
        .32f,.84f,.64f,    // Completion bar
    };
    if (!rgba || count != sizeof(rgb) / sizeof(*rgb)) return 0;
    for (std::uint32_t i = 0; i < count; ++i) rgba[i] = rgb[i];
    return 1;
}
