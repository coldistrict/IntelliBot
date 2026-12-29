// The Rust core. `native/crates/engine/src/ffi.rs` explains each function.
#pragma once

typedef struct IBEngine IBEngine;

void ib_open(const char *config, void *context,
             void (*opened)(void *context, const IBEngine *engine, const char *problem));

void ib_call(const IBEngine *engine, const char *method, const char *params, void *context,
             void (*reply)(void *context, const char *json));
