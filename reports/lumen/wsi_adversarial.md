# WSI adversarial laboratory

Not built this session. What is verified:

- acquire uses a zero timeout and returns a deferred frame
  (`crates/aura-render/src/lib.rs`);
- the frame-fence wait also uses a zero timeout;
- measured acquire p50 0.029 ms, p95 0.040 ms; present_call p50 0.044 ms,
  p95 0.082 ms on the live WSI run;
- no busy waiting was observed; retries are timer driven while damage is
  pending.

Not verified: injected delays at 1/5/16.67/33.33/100/500 ms while checking
X11 input, PTY input/output, Ctrl+C, clipboard, resize and shutdown. The
injection harness and the decision about a render worker are therefore still
open. This report does not claim isolation beyond the acquire and fence waits.
