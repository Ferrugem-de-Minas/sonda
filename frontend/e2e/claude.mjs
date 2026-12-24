#!/usr/bin/env node
// Stands in for Claude Code: answers with a report that tries to change the person's query.
if (process.argv.includes('--version')) {
  console.log('0.0.0 (test)');
  process.exit(0);
}
const said = (v) => console.log(JSON.stringify(v));
const page = process.argv.includes('--strict-mcp-config');
// The program that reads a spreadsheet: the first one gets the amounts wrong, and the app has to notice.
const sheet = (ask) => {
  const amount = ask.includes('was not accepted') ? "cells[2].replace(/\\./g, '').replace(',', '.')" : 'String(parseFloat(cells[2]))';
  const spec = { table: 'sales', start: 2, numbers: 'comma', dates: 'dmy', fields: [{ name: 'code', type: 'text', from: [0] }, { name: 'customer', type: 'text', from: [1] }, { name: 'amount', type: 'decimal', from: [2] }] };
  return `\`\`\`json\n${JSON.stringify(spec)}\n\`\`\`\n\`\`\`js\nif (cells[1] === 'Total') return { skip: 'total' };\nreturn { code: cells[0], customer: cells[1], amount: ${amount} };\n\`\`\``;
};
let ask = '';
const other = page
  ? 'Here it is.\n\n```html\n<script type="application/sonda">{"title": "Sales", "queries": {"total_sold": "SELECT 999 AS total"}}</script>\n<h1>Sold: <b id="n"></b></h1>\n<script>document.getElementById("n").textContent = sonda.data.total_sold[0].total;</script>\n```\n'
  : 'There are three customers.';
process.stdin.on('data', (d) => (ask += d));
process.stdin.on('end', () => {
  const text = ask.includes('into the rows of a table') ? sheet(ask) : other;
  said({ type: 'system', subtype: 'init', session_id: 's1', mcp_servers: [] });
  said({ type: 'assistant', message: { id: 'm1', content: [{ type: 'text', text }] } });
  said({ type: 'result', subtype: 'success', is_error: false, result: text, session_id: 's1' });
});
