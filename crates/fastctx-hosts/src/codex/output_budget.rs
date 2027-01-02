//! A raw MCP reply, a Code Mode cell's prints and the item stored in
//! conversation history have separate limits. Only the host builds the
//! final Responses input, so a bound on the MCP reply alone cannot protect it.

/// Responses accepts 16,384 parts in one tool output. In Codex 0.177.1 and
/// 0.180.0 each nonempty text part costs at least one history unit, even if
/// it is just one byte. Reserve slots for media and omission notices, then
/// round down before Codex adds its 20% serialization allowance. This is a
/// text bound, not a limit on the number of images a script can synthesize.
const RESPONSE_PARTS: u64 = 16_384;
const RESERVED_PARTS: u64 = 384;
const HISTORY_UNITS: u64 = RESPONSE_PARTS - RESERVED_PARTS;
pub(super) const HISTORY_TOKENS: u64 = HISTORY_UNITS * 5 / 6;

/// Leave room for the host header and the script's own diagnostics. A
/// one-time context update must fit beside a normal command's output.
pub const PRINT_UNITS: usize = HISTORY_UNITS as usize - 1_000;

/// The exec pragma budgets the script's prints. It cannot override
/// the separate history limit or a provider's limit on content parts.
pub const SCRIPT_OUTPUT: &str = "\
In Code Mode, begin every `exec` script with `// @exec: {\"max_output_tokens\": 60000}` on its own first line. Put other settings like `yield_time_ms` in that JSON. Set `max_tokens` on `functions.wait` separately. \
Use `text(s)` once per string, never per character or row. Join lists first. History has a separate limit: use `store` and `load` to print long results in batches of up to 60,000 UTF-8 bytes per call. Forward images and audio separately.\n\n";

/// A direct MCP tool has its own budget. Keep room for the host header,
/// including timing and cell status (up to 195 UTF-8 bytes). Round up so
/// the result fits after Codex adds the serialization allowance. This also
/// preserves the login-level budget requested by existing installations.
pub fn output_limit(budget: usize) -> u64 {
    const HEADER_TOKENS: u128 = 195_u128.div_ceil(4);
    ((budget as u128 + HEADER_TOKENS) * 5).div_ceil(6) as u64
}
