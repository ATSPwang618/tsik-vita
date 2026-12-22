/* Host regression: compile with cc -std=c11 tests/test_movie_rebind.c. */
#include <assert.h>
#include <stdint.h>
#include <stdlib.h>

typedef struct { const void *data; } SceGxmTexture;
typedef struct KvGxm KvGxm;
typedef struct KvGxmTexture {
    KvGxm *owner;
    struct KvGxmTexture *next;
    SceGxmTexture descriptor;
    uint32_t width, height, pitch, bpp, storage, ready, last_use, last_read, last_write;
} KvGxmTexture;
struct KvGxm {
    int scene_open, asynchronous, finishes;
    KvGxmTexture *textures;
    KvGxm *context;
    uint32_t completed;
};
enum { KV_STATE = -2, KV_BAD_ARGUMENT = -1, KV_ALLOC = -4, KV_TEXTURE_MOVIE = 1,
       KV_PERF_FINISH_MOVIE = 2, SCE_GXM_TEXTURE_FORMAT_YVU420P2_CSC1 = 3 };
static int active(KvGxm *g) { return g != NULL; }
static int fail(KvGxm *g, const char *name, int error) { (void)g; (void)name; return error; }
static int texture_owned(KvGxm *g, KvGxmTexture *t) { return t->owner == g; }
static int async_submission(const KvGxm *g) { return g->asynchronous; }
static uint32_t completed_sequence(const KvGxm *g) { return g->completed; }
static void perf_finish(KvGxm *g, int reason) { assert(reason == KV_PERF_FINISH_MOVIE); ++g->finishes; }
static int sceGxmTextureInitLinear(SceGxmTexture *d, const void *frame, int format,
        uint32_t w, uint32_t h, int mips) {
    (void)format; (void)w; (void)h; (void)mips; d->data = frame; return 0;
}
static int sceGxmTextureValidate(SceGxmTexture *d) { return d->data ? 0 : -1; }
#include "../knife/vita/movie_gxm.inc"

int main(void) {
    _Alignas(64) static uint8_t frames[2][64];
    KvGxm g = { .asynchronous = 1, .completed = 9 };
    g.context = &g;
    KvGxmTexture *t = NULL;
    assert(kv_gxm_movie_texture_create(&g, frames[0], 960, 540, &t) == 0);
    t->last_read = t->last_use = 9;
    assert(kv_gxm_movie_texture_rebind(&g, t, frames[1], 960, 540) == 0);
    assert(g.finishes == 0 && t->descriptor.data == frames[1] && !t->last_use);
    // Finishing cache conversion before the decoder ACK is never optional.
    assert(kv_gxm_movie_gpu_finish(&g) == 0 && g.finishes == 1);
    assert(kv_gxm_movie_texture_rebind(&g, t, frames[0], 960, 540) == 0 && g.finishes == 2);
    t->last_read = t->last_use = 10;
    assert(kv_gxm_movie_texture_rebind(&g, t, frames[1], 960, 540) == 0 && g.finishes == 3);
    t->last_read = t->last_use = 8;
    g.asynchronous = 0;
    assert(kv_gxm_movie_texture_rebind(&g, t, frames[0], 960, 540) == 0 && g.finishes == 4);
    g.asynchronous = 1;
    t->last_read = t->last_use = 9;
    t->last_use = 10;
    assert(kv_gxm_movie_texture_rebind(&g, t, frames[1], 960, 540) == 0 && g.finishes == 5);
    t->last_use = t->last_read = t->last_write = 9;
    assert(kv_gxm_movie_texture_rebind(&g, t, frames[0], 960, 540) == 0 && g.finishes == 6);
    t->last_read = t->last_use = 9;
    assert(kv_gxm_movie_texture_rebind(&g, t, frames[1]+1, 960, 540) < 0);
    assert(t->descriptor.data == frames[0] && t->last_read == 9);
    g.scene_open = 1;
    assert(kv_gxm_movie_texture_rebind(&g, t, frames[1], 960, 540) < 0);
    assert(t->descriptor.data == frames[0]);
    free(t);
}
