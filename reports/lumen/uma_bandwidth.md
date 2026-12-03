# UMA bandwidth

An RGBA8 1920x1080 image is 8,294,400 bytes (7.91 MiB). A full copy reads
7.91 MiB and writes 7.91 MiB, 15.82 MiB of logical traffic, which at 60 Hz
would be about 949 MiB/s and at 120 Hz about 1898 MiB/s.

Measured on this APU, the offscreen image-to-buffer copy plus barriers costs
about 1.9-2.4 ms at 1080p, i.e. roughly 16 MiB / 2.1 ms ~= 7.6 MiB/ms, about
8 GB/s of effective traffic through that path. This is a measured effective
rate for a host-visible readback, not the DRAM peak; the point is that a full
surface copy is expensive enough to dominate the render pass.

Consequences:

- copy-based damage (R1) cannot win: the copy alone is about 2 ms against a
  0.93 ms full-grid render;
- the 1080p clear at about 90 us shows the fill path is far cheaper than a
  read-modify-write copy;
- `DEVICE_LOCAL` on this APU is shared system memory; no dedicated VRAM was
  observed (`vulkaninfo` reports an integrated device with UMA).

No memory strategy was changed. The only new allocation is the timestamp
query pool (10 queries).
