/** The position of the line that names the columns, or -1. */
export function headerAt(rows: string[][]): number {
  const width = rows[0]?.length ?? 0;
  return rows.slice(0, 30).findIndex((r) => {
    const words = r.filter((c) => /\p{L}/u.test(c)).length;
    return words >= 2 && words >= width * 0.6;
  });
}
