// The filters of several spreads over the asteroid files, from dense to a
// few rows across the file: what `remote-cost.ts`' `filtered` and
// `screens` passes measure, and what `data/figure-check.ts` rebuilds their
// rows from. `sql` is the filter's test as a `CASE` keeps it; `typed`, the
// command that types it through the page.

export const SPREADS: { name: string; sql: string; typed: string }[] = [
  { name: 'class = MBA', sql: `"class" = 'MBA'`, typed: 'filter class = MBA' },
  { name: 'neo = Y', sql: `"neo" = 'Y'`, typed: 'filter neo = Y' },
  { name: 'e > 0.5', sql: '"e" > 0.5', typed: 'filter e > 0.5' },
  { name: 'class = TNO', sql: `"class" = 'TNO'`, typed: 'filter class = TNO' },
  { name: 'e > 0.95', sql: '"e" > 0.95', typed: 'filter e > 0.95' },
  { name: 'full_name contains ceres', sql: `contains(lower("full_name"), lower('ceres'))`, typed: 'filter full_name contains ceres' },
];
