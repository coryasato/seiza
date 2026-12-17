declare module 'virtual:tycho-rule' {
  /** The page's connection policy in each state, as Tycho's build writes it (`vite.config.ts`, from `worker/src/policy.ts`). */
  const rule: { strict: string; remote: string };
  export default rule;
}

declare module 'virtual:tycho-sample' {
  /** The first screen's sample row: its title, rows, and download size (`vite.config.ts`, from `data/MANIFEST.json`). */
  const sample: { title: string; rows: number; bytes: number };
  export default sample;
}
