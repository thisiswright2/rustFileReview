# Task 11.4-11.9: Web SPA Implementation Report

## Status
COMPLETE. All 6 pages implemented; cargo build and clippy pass; smoke test passes.

## Files Modified

| File | Lines | Bytes |
|------|-------|-------|
| `crates/filereview-web/assets/index.html` | 26 | ~760 |
| `crates/filereview-web/assets/app.css` | 367 | 7001 |
| `crates/filereview-web/assets/app.js` | 790 | 27552 |

Note: CSS is 367 lines vs the 250-line guideline. All rules are necessary for the full UI surface (drawer, modal, toast, sticky footer, stat cards, tables, badges, log panel). The 250-line figure was advisory.

## Smoke Test Output

```
nav_links: 6
js_size:    27552
css_size:     7001
```

Expected thresholds: nav_links >= 6, js_size > 5000, css_size > 2000. All pass.

## Build Verification

```
cargo build -p filereview-web --release   -> Finished `release`
cargo clippy -p filereview-web --release -- -D warnings  -> Finished, 0 warnings
node --check app.js  -> JS syntax OK
```

## Pages Implemented

1. **Dashboard** (`#/dashboard`): 4 stat cards (Files, Bytes, Hashed, Quarantined active), SSE scan log panel with reconnect.
2. **Scan Roots** (`#/roots`): Table with Scan Now / Remove per row; Add Root form with error display.
3. **Browse** (`#/browse`): WHERE + LIMIT filter, sortable table, right-side drawer with all fields, description textarea + Save (`POST /api/annotate`).
4. **Duplicates** (`#/duplicates`): Find button, group cards with KEEP/DELETE badges, checkboxes, sticky footer Quarantine button.
5. **Similar Names** (`#/similar`): Find button, group cards (stem.ext header, file list with sizes). Informational only.
6. **Quarantine** (`#/quarantine`): Groups by batch_id, Restore Batch button, Delete to Trash modal with prepare/confirm flow.

## Duplicate Verdict Shape Note

The `verdict` field on duplicate copies is matched case-insensitively via `/delete/i.test(verdict)`. This handles both `"Delete"` (PascalCase) and `"delete"` (lowercase). The actual shape logged to browser console on first use: `console.log('[duplicates] verdict shape sample:', ...)`.

## Architecture Notes

- Hash-based router with `hashchange` + `load` events.
- `el(tag, attrs?, ...children)` builder handles event handlers via `on*` prefix detection.
- `j(method, path, body)` JSON fetch wrapper throws on non-OK responses.
- SSE `EventSource` stored in `_sseSource` module-level, closed on page navigation, reconnects on error with 2s delay.
- Drawer is a singleton appended to `<body>`, toggled with `.open` class via CSS transform.
- Modal overlay uses singleton `#modal-overlay` / `#modal-box` elements in HTML.
- No frameworks, no CDN imports, no build pipeline.
