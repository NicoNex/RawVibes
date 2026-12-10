// RawVibes' editor behind a C ABI (ffi/src/lib.rs): commands in, state out as JSON.
#pragma once
#include <stdbool.h>
#include <stddef.h>
#include <stdint.h>

typedef struct {
    void *ctx;
    void (*wake)(void *ctx);
    // kind: state, constants, gallery, libraryPhotos, library, roll, frames, live, or written (a path, as a JSON string).
    void (*publish)(void *ctx, const char *kind, const char *json);
    void (*image)(void *ctx, const char *key, const uint8_t *pixels, size_t len, uint32_t width, uint32_t height, bool half);
    void (*drop_image)(void *ctx, const char *key);
    void (*shrink_image)(void *ctx, const char *key);
    void (*toast)(void *ctx, const char *text, const char *action, int32_t id);
    void (*dialog)(void *ctx, const char *kind, const char *options);
} RvCallbacks;

// `share`: the installed data folder (the bundle's share/), or NULL.
bool rv_start(RvCallbacks callbacks, const char *share);
void rv_pump(void);
bool rv_cmd(const char *name, const char *args);
char *rv_tr(const char *text);
void rv_free(char *s);
void rv_shutdown(void);
