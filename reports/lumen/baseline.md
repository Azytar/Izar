# Baseline

| ID | Meaning | Commit |
| --- | --- | --- |
| B0 | Aura before ZERO WASTE | 80c5660 |
| B1 | ZERO WASTE | 1b5768f |
| B2 | PHOTON | d492d82 |
| B3 | LUMEN | engineering/izar-lumen |

Inherited B2 state was verified, not trusted: HEAD was d492d82 on
`engineering/izar-photon`, clean tree, and the released binary matched the
PHOTON report SHA-256
`3578e2ae2cccffdd27e2180b6c53870093fab08432e683560bdec851767f9e4a`.
The two PHOTON defects remain fixed in B3:

- `shader_demote_to_helper_invocation` is requested and required
  (`crates/aura-render/src/lib.rs`);
- swapchain acquire uses a zero timeout and returns a deferred frame.

B0/B1/B2 were not rebuilt in this session. Historical throughput and latency
numbers come from the inherited reports and are labelled as such. Only B2 to
B3 claims are made by LUMEN.
