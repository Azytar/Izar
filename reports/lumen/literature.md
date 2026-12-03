# Literature

Primary sources were not fetched in this session, so this file records only
what was actually used rather than a link list with invented applicability.

Used as local evidence:

- Vulkan query semantics (`vkCmdWriteTimestamp2`, `vkGetQueryPoolResults`,
  `vkResetQueryPool`, `hostQueryReset`): enforced by the Khronos validation
  layer and synchronization validation installed on this machine (1.4.363),
  which caught two real defects in the first instrumentation version.
- Mesa RADV 26.3.1 and ACO as installed; `vulkaninfo`, `glxinfo` and
  `pp_dpm_sclk` for the effective device and clock.
- The inherited PHOTON and ZERO WASTE reports for B0-B2 history.

No claim in this campaign depends on an unread paper or on RDNA guidance
applied blindly to GFX9. The required December 2026 reading list (Vulkan
spec chapters, Mesa/RADV source, AMD GCN material, comparative terminals) is
still to be worked through; `reports/lumen/literature.md` will be extended
with source -> mechanism -> hypothesis -> GFX9 applicability -> experiment ->
evidence -> decision entries when that is done.
