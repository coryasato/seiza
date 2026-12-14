/**
 * What every answer of Tycho's says about who may frame it and how its type
 * is read: the Worker's (`index.ts`), the dev and preview servers', and the
 * build's `_headers` (`web/vite.config.ts`). A page that frames Tycho could
 * have a visitor press "Open the file" through the frame, the switch's
 * cookie going along from a same-site page (docs/hosting.md, "Headers on every answer").
 * Tycho's alone, not shared-web's: the observatory frames its own contenders.
 * The whole content policy is "Trust"'s (`queue/trust.md`), which starts
 * from these.
 */
export const FRAMING_HEADERS = {
  'Content-Security-Policy': "frame-ancestors 'none'",
  // For a browser that doesn't read `frame-ancestors`.
  'X-Frame-Options': 'DENY',
  'X-Content-Type-Options': 'nosniff',
} as const;
