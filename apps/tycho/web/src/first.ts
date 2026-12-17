/**
 * The entry's first import (`main.ts`), so it runs before any other module
 * of the page does: what the connection policy can't stop is taken away
 * here. A WebRTC connection reaches another host whatever the policy says
 * (STUN datagrams in Chromium and WebKit, `webrtc 'block'` not honored), and
 * nothing of Tycho's makes one, so its constructors are deleted before any
 * other script could call them (`docs/DECISIONS.md`, "Scope", 2026-12-16,
 * "What the policy can't stop…"). This deletes the page's own alone: a
 * fresh `about:blank` frame is a realm of its own with them whole, and the
 * policy doesn't stop such a frame, so what holds it is that no script on
 * the page makes or reaches one. `web/scripts/page-rules.ts` fails on a use
 * of WebRTC's constructors or a frame in `web/src/`, and on the other ways
 * out the policy doesn't stop (a window opened, the page navigated by
 * script).
 *
 * Nothing here may touch the page beyond the global object: the prerender
 * imports no part of this, and the head's script runs before it.
 */
for (const name of ['RTCPeerConnection', 'webkitRTCPeerConnection', 'mozRTCPeerConnection'] as const) {
  delete (globalThis as Record<string, unknown>)[name];
}
