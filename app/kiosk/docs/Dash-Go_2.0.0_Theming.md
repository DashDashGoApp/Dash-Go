# Dash-Go 2.0.0 — theming in the native kiosk

The native kiosk (`dashgo-kiosk`) paints every theme the web dashboard offers. It does not have
its own theme engine: it consumes the same theme registry and CSS custom properties as the web
UI, and resolves them to colours the way WebKitGTK does, so a theme looks the same on either
display.

## The palette

`src/visual/palette.rs` — `Palette`, a typed view over the active theme's colour variables. Dash-Go
themes carry exactly **15** custom properties (`app/ui/js/config-theme-meta.js` `THEME_BASE`,
mirrored from the dashboard `:root` block in `app/ui/css/dashboard/base.css`):

```
--bg --panel --fg --dim --dimmer --line --line-soft
--today --sat --sun --accent --pay --endtime --altweek --todaywash
```

Named accessors (`bg()`, `panel()`, `accent()`, …) plus `var(name)` for anything else.
Constructors: `from_theme(slug)` (the generated theme table over the base palette),
`from_vars(&BTreeMap<String,String>)` (a resolved map — raw `#hex`/`rgba()` or the normalised
`rgb()` strings `StyleTable::vars` holds), `from_table(&StyleTable)`, `basic()`. A variable the
active theme does not define falls back to the base value, the same fallback the web UI gets from
its own `:root`; an unknown slug is `basic`.

## Mixing colours

`src/visual/varcolor.rs` — `Rgba` (gamma sRGB, float) with the two serialisation forms WebKit
keeps, `parse()`, `mix(a, pct, b)` for CSS Color 5 `color-mix(in srgb, A p%, B)`, and
`ctrl_tokens(&Palette) -> CtrlTokens` (the 25 colour tokens of `app/ui/css/control/tokens.css`).

`mix` reproduces WebKitGTK 2.52.6's arithmetic rather than re-deriving it: components are
premultiplied in `f32`, multiplied by the **double** CSS multiplier, narrowed back to `f32`, and
divided by the `f32` result alpha. sRGB is interpolated on the gamma-encoded components (CSS
Color 5 §12.3); a linear-light blend is a different colour, and the gate proves it.

Serialisation is the computed value WebKit reports:

| token kind | storage | serialised as |
|---|---|---|
| plain variable (`--ctrl-line`, `--ctrl-fill`, `--ctrl-warn-fg`, …) | `SRGBA<uint8_t>` | `rgb(r, g, b)` / `rgba(r, g, b, a)` from 8-bit channels |
| `color-mix()` result | `SRGBA<float>` | `color(srgb r g b / a)` — 6 decimal places, trailing zeros trimmed, ` / a` omitted when opaque |

## The gate

`tests/palette_ctrl_tokens.rs` + `fixtures/themes/ctrl_mix_vectors.json` (synthetic, 8 themes ×
25 tokens = **200** values; themes `basic, lunar, paper, thanksgiving, softmorning, daylight,
midnight, sunset`). The vectors are captured by `tools/capture/capture_ctrl_mix.sh` (maintainer tooling, not in the published source): the web UI's
`tokens.css` and theme registry loaded in `dg-webkit:2.52.6`, each theme applied the way
`applyTheme` does it (one `:root{}` node + `data-theme`), and each token read back through a probe
element (`color: var(--ctrl-x)` → `getComputedStyle(probe).color`). All 200 match
channel-for-channel. Blending in linear-light instead of sRGB changes 152 of them, and the test
ships that variant (`linear_light_blend_does_not_reproduce_webkit`) so the comparison stays
discriminating if the vectors are ever re-captured.

Light themes (`paper`, `softmorning`, `daylight`, …) override popup, Control, launcher and app
surfaces through the same CSS blocks the web UI uses; the kiosk's per-surface painters read
them through `Palette` and the light-theme token helpers rather than hard-coded colours.

## Rules for new painters

1. **Pick the raw palette when exactness matters.** `ThemedStyles::palette` carries the declared
   values; `StyleTable::vars` carries them after `themepaint::normalize`, i.e. 8-bit `rgba()` — a
   declared alpha with sub-byte precision moves (`rgba(255,255,255,0.025)` → `0.024`).
   `tests/palette_ctrl_tokens.rs::palette_from_normalised_vars_is_within_one_byte` pins the size of
   that difference.
2. **Never invent a token.** `--card` and `--danger` are not theme variables: `--card` exists once,
   in the `basic` `:root`, and no theme overrides it; `--danger` is never declared — every use is
   `var(--danger, var(--sun))`.
3. **Keep the serialisation in one place.** A painter that needs a colour string uses
   `Rgba::css()` (`render::util::color` already parses `color(srgb …)`).
