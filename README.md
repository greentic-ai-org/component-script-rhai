# component-script-rhai

Rhai-driven Greentic component that executes user-provided scripts over a generic invocation envelope
(`config`, `msg`, `payload`, `state`, and `connections`) and returns a structured component result.

## Requirements

- Rust 1.89+
- `wasm32-wasip2` target (`rustup target add wasm32-wasip2`)

## Configuration

`schemas/component.schema.json` documents the config contract:

- `script` (string, required): Rhai source to execute.
- `result_mode` (`wrap` | `raw`, default `wrap`): Wrap script return value in `{output: ...}` or return it directly.
- `on_error` (`fail` | `continue`, default `fail`): Whether to fail the component on script error.

Scripts receive `msg`, `payload`, `state`, and `connections` in scope. Returning a map with `__greentic`
allows setting payload/control directly:

```rhai
return #{
    __greentic: {
        payload: #{ confirmed: true },
        out: ["next_node"],
        err: ["error_node"]
    }
};
```

State mutations persist even if the script errors.

## Running locally

```bash
cargo build --target wasm32-wasip2
cargo test
ci/local_check.sh
```

The manifest references the release artifact at
`target/wasm32-wasip2/release/component_script_rhai.wasm`. Update its hash via
`greentic-component inspect --json target/wasm32-wasip2/release/component_script_rhai.wasm`.

## Deterministic flow calculations (v0.6)

The discoverable `execute` operation accepts `{config, payload, state}`. Its
inline input/output schemas are exported by `node@0.6.0#describe`. Use
`config.result_mode: "raw"` to return an object without the legacy `output` wrapper.

A script can select/filter/map records, sort collections and aggregate values.
It cannot call another flow, access the network or price a product by itself.
The calling flow retrieves records, invokes child flows, and supplies the data.

For money, use decimal **strings** and `decimal_add`, `decimal_sub`, `decimal_mul`,
`decimal_div`, `decimal_cmp`, `decimal_round(value, places, mode)` and
`decimal_div_round(a, b, places, mode)`. Exact operations reject overflow,
underflow and precision loss; repeating division requires explicit rounding.
Supported policies are `half_even`, `half_away_from_zero` and `toward_zero`.
Currency, rounding policy, price applicability and discount rules come from the
flow's stated inputs or records; the component chooses none of them.

```rhai
let billable = decimal_mul(decimal_mul(payload.quantity, payload.usage), payload.months);
#{ billable_quantity: billable, amount: decimal_mul(billable, payload.unit_price) }
```

The operation returns `{result, state_updates, status, errors}`. With
`config.on_error: "continue"`, script failures return `status: "incomplete"`
and errors as data, so a parent can identify the affected product and continue.
The default `fail` raises a runtime error. A successful script can still return a
business-level incomplete result; callers must check that result as well.
State updates are script-local data, not automatic writes to flow variables.

Execution is bounded to 100,000 script operations, 10,000 array/map elements,
32 call levels, and 1 MiB strings. Inputs outside the script integer range fail
explicitly. Monetary calculations never silently substitute zero for bad input.

Clock functions are not installed, and script module imports are disabled.
