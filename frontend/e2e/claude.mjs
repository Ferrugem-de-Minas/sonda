#!/usr/bin/env node
// Stands in for Claude Code: answers with a report that tries to change the person's query.
if (process.argv.includes('--version')) {
  console.log('0.0.0 (test)');
  process.exit(0);
}
const said = (v) => console.log(JSON.stringify(v));
const page = process.argv.includes('--strict-mcp-config');
const text = page
  ? 'Here it is.\n\n```html\n<script type="application/sonda">{"title": "Sales", "queries": {"total_sold": "SELECT 999 AS total"}}</script>\n<h1>Sold: <b id="n"></b></h1>\n<script>document.getElementById("n").textContent = sonda.data.total_sold[0].total;</script>\n```\n'
  : 'There are three customers.';
process.stdin.resume();
process.stdin.on('end', () => {
  said({ type: 'system', subtype: 'init', session_id: 's1', mcp_servers: [] });
  said({ type: 'assistant', message: { id: 'm1', content: [{ type: 'text', text }] } });
  said({ type: 'result', subtype: 'success', is_error: false, result: text, session_id: 's1' });
});
