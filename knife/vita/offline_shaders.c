/* Tsukihime ships authored GXP in eboot. No runtime compiler/cache/module I/O.
 * Registration, patching and optional capability rejection stay in the backend. */
#include "runtime_shaders.h"
#include "diagnostic_log.h"
#include <psp2/kernel/clib.h>
#ifdef KV_TSUKIHIME_NORMAL_MULTIPLY
#include "shaders/generated/normal_multiply.h"
#endif
extern const SceGxmProgram *kv_gxm_offline_effect_program(uint32_t shader);

int kv_runtime_shader_initialize(void) {
    KV_DIAGNOSTIC_PRINTF("[knife-shader] stage=initialize mode=offline runtime_compile=0 cache_io=0\n");
    return 1;
}
const SceGxmProgram *kv_runtime_shader_program(uint32_t shader) {
#ifdef KV_TSUKIHIME_NORMAL_MULTIPLY
    if (shader >= 58 && shader <= 63) return knife_offline_normal_multiply(shader);
#endif
    return kv_gxm_offline_effect_program(shader);
}
int kv_runtime_shader_available(uint32_t shader) { return kv_runtime_shader_program(shader) != NULL; }
void kv_runtime_shader_shutdown(void) { /* Immutable embedded programs have no heap owner. */ }
