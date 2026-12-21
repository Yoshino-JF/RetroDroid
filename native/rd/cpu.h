#pragma once
#include <stdint.h>
#if defined(_WIN32)
#define RD_API __declspec(dllexport)
#else
#define RD_API __attribute__((visibility("default")))
#endif
#ifdef __cplusplus
extern "C" {
#endif
typedef struct rd_cpu rd_cpu;
typedef struct { uint32_t r[16], s[64], cpsr, fpscr; } rd_state;
enum rd_result { RD_STOP=0, RD_BUDGET=1, RD_UNSUPPORTED=2, RD_FAULT=3, RD_INVALID=4, RD_HOST=5 };
// Single-threaded, little-endian Thumb test windows. The caller owns memory,
// which must remain stable until destruction. Code and exit PC are immutable.
// A non-null validity bitmap has one byte per 32-byte chunk and forces checked accesses.
// RD_STOP, RD_BUDGET and RD_HOST commit register state. On any other exit, discard memory
// as well: guest stores can have taken effect before the exit. No live fallback yet.
RD_API rd_cpu* rd_create(uint8_t* memory, uint32_t size, uint32_t exit_pc, const uint8_t* valid);
// Single guest CPU, immutable code. [0x10000,0x1f000) is reserved for HLE slots.
// 0x1fff0 and 0x1ffe0 are the scheduler's return and thread-exit addresses.
RD_API rd_cpu* rd_create_live(uint8_t* memory,uint32_t size,uint32_t code_begin,uint32_t code_end);
RD_API uint64_t rd_ticks(const rd_cpu* cpu);
#if defined(RD_COMPARE_PROBE) || defined(RD_SHORT_COMPARE)
// Only the importing loader knows the addresses. No game-specific PCs.
RD_API int rd_bind_compare(rd_cpu* cpu,uint32_t slot,uint32_t kind);
#endif
#if defined(RD_COMPARE_PROBE)
RD_API uint64_t rd_compare_count(const rd_cpu* cpu);
#endif
RD_API int rd_run(rd_cpu* cpu, rd_state* state, uint32_t ticks);
RD_API void rd_destroy(rd_cpu* cpu);
#ifdef __cplusplus
}
#endif
