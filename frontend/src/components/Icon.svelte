<script lang="ts">
  // Small stroke icon set drawn for Sonda (24px grid, 1.7 stroke).
  let { name, size = 16 }: { name: string; size?: number } = $props();
  const P: Record<string, string> = {
    db: 'M4 6c0-1.7 3.6-3 8-3s8 1.3 8 3-3.6 3-8 3-8-1.3-8-3Zm0 0v12c0 1.7 3.6 3 8 3s8-1.3 8-3V6M4 12c0 1.7 3.6 3 8 3s8-1.3 8-3',
    schema: 'M3 7.5 12 3l9 4.5-9 4.5-9-4.5Zm0 4.5 9 4.5 9-4.5M3 16.5 12 21l9-4.5',
    table: 'M3.5 5.5a2 2 0 0 1 2-2h13a2 2 0 0 1 2 2v13a2 2 0 0 1-2 2h-13a2 2 0 0 1-2-2v-13ZM3.5 9.5h17M3.5 15h17M9.5 9.5v11',
    view: 'M2.5 12s3.5-6.5 9.5-6.5 9.5 6.5 9.5 6.5-3.5 6.5-9.5 6.5S2.5 12 2.5 12Zm9.5 2.8a2.8 2.8 0 1 0 0-5.6 2.8 2.8 0 0 0 0 5.6Z',
    matview: 'M3.5 5.5a2 2 0 0 1 2-2h13a2 2 0 0 1 2 2v13a2 2 0 0 1-2 2h-13a2 2 0 0 1-2-2v-13Zm4 6.5s1.8-3 4.5-3 4.5 3 4.5 3-1.8 3-4.5 3-4.5-3-4.5-3Z',
    // An open book: key → value lookups (ClickHouse dictionaries).
    dictionary: 'M12 6.5c-1.8-1.6-4.6-2.3-8-2v13c3.4-.3 6.2.4 8 2 1.8-1.6 4.6-2.3 8-2v-13c-3.4-.3-6.2.4-8 2Zm0 0v13',
    function: 'M14.5 3.5c-2.5 0-3.3 1.6-3.7 4L9.2 16.8c-.4 2.3-1.2 3.7-3.7 3.7M7 9.5h8.5M15 13l5 6m0-6-5 6',
    procedure: 'M5 4.5h10l4 4v11a1 1 0 0 1-1 1H5a1 1 0 0 1-1-1v-14a1 1 0 0 1 1-1Zm3 8h8m-8 4h5',
    sequence: 'M5 7h3v10M5 17h6m3-10h5l-4 4.5c2.5 0 4 1.2 4 3s-1.5 2.9-3.2 2.9c-1.2 0-2.2-.5-2.8-1.4',
    trigger: 'M13 2.5 5 13.5h6l-1 8 8-11h-6l1-8Z',
    foreign: 'M3.5 5.5a2 2 0 0 1 2-2h13a2 2 0 0 1 2 2v13a2 2 0 0 1-2 2h-13a2 2 0 0 1-2-2v-13Zm5 10.5 7-7m-5 0h5v5',
    partitioned: 'M3.5 5.5a2 2 0 0 1 2-2h13a2 2 0 0 1 2 2v13a2 2 0 0 1-2 2h-13a2 2 0 0 1-2-2v-13ZM12 3.5v17M3.5 12h17',
    column: 'M8 4v16M16 4v16M5 4h14M5 20h14',
    key: 'M14.5 9.5a4 4 0 1 0-3.6 4L5 19.5V21h3v-2h2v-2h2l1.5-1.5M15.8 8.2h.01',
    link: 'M10 14a4 4 0 0 0 5.7 0l3.3-3.3a4 4 0 0 0-5.7-5.7l-1 1M14 10a4 4 0 0 0-5.7 0L5 13.3A4 4 0 0 0 10.7 19l1-1',
    chevron: 'm9 6 6 6-6 6',
    plus: 'M12 5v14M5 12h14',
    play: 'M7 4.8v14.4a.8.8 0 0 0 1.2.7l11.3-7.2a.8.8 0 0 0 0-1.4L8.2 4.1a.8.8 0 0 0-1.2.7Z',
    playall: 'M3 5v14l8.5-7L3 5Zm9.5 0v14L21 12l-8.5-7Z',
    stop: 'M6 6h12v12H6z',
    download: 'M12 4v11m0 0 4.5-4.5M12 15l-4.5-4.5M4.5 19.5h15',
    refresh: 'M20 11a8 8 0 0 0-14.6-4.5M4 4v4h4m-4 5a8 8 0 0 0 14.6 4.5M20 20v-4h-4',
    sun: 'M12 16a4 4 0 1 0 0-8 4 4 0 0 0 0 8Zm0-13v1.5m0 15V21m9-9h-1.5m-15 0H3m15.4-6.4-1 1m-10.8 10.8-1 1m12.8 0-1-1M6.6 6.6l-1-1',
    moon: 'M20 14.5A8 8 0 1 1 9.5 4a6.5 6.5 0 0 0 10.5 10.5Z',
    close: 'm6 6 12 12M18 6 6 18',
    search: 'm20 20-4.2-4.2M11 18a7 7 0 1 0 0-14 7 7 0 0 0 0 14Z',
    sql: 'M8 8 4 12l4 4m8-8 4 4-4 4m-2.5-10-3 12',
    edit: 'M4 20h4L19 9l-4-4L4 16v4Zm9-13 4 4',
    trash: 'M5 7h14m-9 0V4.5h4V7m-7 0 .8 12.2a1 1 0 0 0 1 .8h6.4a1 1 0 0 0 1-.8L18 7',
    plug: 'M9 3v5m6-5v5M6.5 8h11v3a5.5 5.5 0 0 1-11 0V8Zm5.5 8.5V21',
    unplug: 'M9 3v5m6-5v5M6.5 8h11v3a5.5 5.5 0 0 1-11 0V8Zm5.5 8.5V21M3 3l18 18',
    history: 'M3.5 12a8.5 8.5 0 1 0 2.5-6M3.5 4v4h4M12 7.5V12l3 2',
    copy: 'M9 9h10.5v10.5H9zM15 9V4.5H4.5V15H9',
    filter: 'M4 5h16l-6 7.5V19l-4 1.5v-8L4 5Z',
    warn: 'M12 4 2.8 19.5h18.4L12 4Zm0 6v4.5m0 2.5v.01',
    info: 'M12 21a9 9 0 1 0 0-18 9 9 0 0 0 0 18Zm0-11v6m0-9v.01',
    lock: 'M6.5 10.5h11v9.5h-11zM8.5 10.5V8a3.5 3.5 0 0 1 7 0v2.5',
    braces: 'M8 4c-2 0-2.5 1-2.5 3v2c0 1.5-.8 3-2.5 3 1.7 0 2.5 1.5 2.5 3v2c0 2 .5 3 2.5 3m8-16c2 0 2.5 1 2.5 3v2c0 1.5.8 3 2.5 3-1.7 0-2.5 1.5-2.5 3v2c0 2-.5 3-2.5 3',
    dots: 'M5 12h.01M12 12h.01M19 12h.01',
  };
</script>

<svg width={size} height={size} viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="1.7" stroke-linecap="round" stroke-linejoin="round" aria-hidden="true">
  <path d={P[name] ?? P.dots} />
</svg>
