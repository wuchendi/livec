# 20261230-0917-camera-effects Add effects to camera and microphone

- **status**: completed
- **priority**: P1
- **owner**: l1-h8pqhr7q-20261230092030/effects
- **createdAt**: 2026-12-30 09:17

## Description

Fulfil PUB-7 to PUB-12, NFR-12 of [requirements.md](../requirements.md). Workstream `effects` of plan [20261230-0917-live-extension-and-meetings](../plan/20261230-0917-live-extension-and-meetings.md).

Acceptance criteria:

- Effects are one module without knowledge of publishing; the studio and the stage use it.
- Skin, filters, backgrounds and sound work with a preview, and choices are kept on the device.
- Drawing runs in a worker where the browser allows it, otherwise on a canvas; it goes on in a background tab on computers.
- Cheaper steps on slow devices, and the plain camera after a failure, are tested.
- The content security policy only gains `wasm-unsafe-eval`, and all files come from the own site.
- The files are loaded only when effects are used.

## ActiveForm

Add effects to camera and microphone

## Dependencies

- **blocked by**: (none)
- **blocks**: 20261230-0917-meeting-web

## Notes

A prototype is in `.tmp/fx/site` of the main worktree (not in Git): WebGL 2 shaders and a 250 KB segmentation model. It ran in Chrome without a graphics card, so its speed there says nothing. Real phones, Safari and the look of skin effects still have to be judged by the product owner.

- complete: Verified in Chrome without a graphics card. Safari, Firefox, phones, the speed of NFR-12 and the look on real faces are part of the acceptance.
