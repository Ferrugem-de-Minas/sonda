/** The conversations with Claude. */
import { rpc } from '../api';
import type { AiStatus } from '../api/generated/AiStatus';
import type { Knowledge } from '../api/generated/Knowledge';
import { tr } from '../lib/i18n';
import { inStyle, reportStyles, writeDraft } from '../lib/reportPage';
import { catalog } from './catalog.svelte';
import { connections } from './connections.svelte';
import { projects } from './projects.svelte';
import { reports, type Given, type ReportQuery } from './reports.svelte';
import { persist, store } from './storage';
import { firstSql, type AiChat, type AiMessage } from './types';
import { ui } from './ui.svelte';
import { workspace } from './workspace.svelte';

class Assistant {
  status = $state<AiStatus | null>(null);

  /** Conversations by connection id. */
  chats = $state<Record<string, AiChat>>(store('sonda.aiChats', {}));

  /** What is being typed in the panel, by connection id. */
  draft = $state<Record<string, string>>({});

  /** Each connection's knowledge, once read. */
  knowledge = $state<Record<string, Knowledge>>({});

  /** Incremented to ask the panel to focus its input. */
  focus = $state(0);

  /** Asks for a page: for the person's queries, or for ones Claude writes. */
  newReport(connId = this.connId ?? connections.activeId ?? projects.mine[0]?.id, picks: ReportQuery[] = []) {
    const c = connections.get(connId ?? picks[0]?.connId);
    ui.dialog = c ? { kind: 'report', connId: c.id, picks } : { kind: 'connection', config: null };
  }

  askReport(connId: string, text: string, page?: { prompt: string; given: Given }) {
    connections.activeId = connId;
    if (this.chat(connId).jobId) return ui.notify(tr('O assistente ainda está respondendo. Espere ou pare a resposta.', 'The assistant is still answering. Wait, or stop the answer.'), 'error');
    ui.toggleAi(true);
    void this.ask(connId, text, page);
  }

  changeReport(id: string) {
    const r = reports.get(id);
    const connId = r?.queries.find((q) => connections.get(q.connId))?.connId;
    if (!r || !connId) return;
    ui.confirm({
      title: tr(`Mudar ${r.name}`, `Change ${r.name}`),
      body: tr('Diga ao Claude o que mudar. O relatório de agora só muda quando você aceitar a resposta.', 'Tell Claude what to change. The current report only changes when you accept the answer.') + (r.locked ? tr(' As suas consultas não mudam.', " Your queries don't change.") : ''),
      input: { label: tr('O que mudar', 'What to change'), value: '', long: true },
      choice: { label: tr('Estilo', 'Style'), value: '', alone: true, options: [{ id: '', label: tr('Manter', 'Keep'), hint: tr('o visual de agora', 'the current look') }, ...reportStyles()] },
      buttons: [
        {
          label: tr('Pedir ao Claude', 'Ask Claude'),
          tone: 'primary',
          action: (what, style) => {
            const ask = tr(`Mude a página HTML deste relatório: ${what || 'só o visual'}`, `Change the HTML page of this report: ${what || 'only the look'}`) + inStyle(style);
            const page = (queries: { name: string; sql: string }[]) => `\n\n\`\`\`html\n${writeDraft({ title: r.name, queries, html: r.html })}\n\`\`\``;
            if (!r.locked) return this.askReport(connId, ask + page(r.queries));
            const queries = $state.snapshot(r.queries);
            this.askReport(connId, ask, { prompt: `${ask}\n\n${queries.map((q) => `${q.name}: ${q.title ?? q.name}\n\`\`\`sql\n${q.sql}\n\`\`\``).join('\n\n')}${page(queries.map((q) => ({ name: q.name, sql: '' })))}`, given: { queries, report: r.id } });
          },
        },
      ],
    });
  }

  /** The connection the assistant talks about: the active tab's, or the one picked. */
  get connId(): string | null {
    const t = workspace.activeTab;
    if (t?.kind === 'report') return reports.get(t.report)?.queries.find((q) => connections.get(q.connId))?.connId ?? connections.activeId ?? null;
    return t?.connId ?? connections.activeId ?? null;
  }

  async loadStatus() {
    try {
      this.status = await rpc('aiStatus', {});
    } catch (e) {
      this.status = { found: false, path: null, version: null, problem: String((e as Error).message ?? e), config: {} };
    }
  }

  async saveConfig(claudePath: string, model: string) {
    this.status = await rpc('saveAiConfig', { claudePath: claudePath || undefined, model: model || undefined });
  }

  async loadKnowledge(connId: string) {
    this.knowledge[connId] = await rpc('aiKnowledge', { id: connId });
    return this.knowledge[connId];
  }

  async saveKnowledge(connId: string, k: Knowledge) {
    this.knowledge[connId] = await rpc('saveAiKnowledge', { id: connId, knowledge: k });
  }

  chat(connId: string): AiChat {
    if (!this.chats[connId]) this.chats[connId] = { messages: [], sessionId: null, jobId: null };
    return this.chats[connId];
  }

  private saveChats() {
    // Keep the last messages of each conversation, without the work in progress.
    const out: Record<string, AiChat> = {};
    for (const [id, c] of Object.entries(this.chats)) {
      out[id] = { messages: c.messages.filter((m) => !m.running).slice(-60), sessionId: c.sessionId, pageOnly: c.pageOnly, jobId: null };
    }
    persist('sonda.aiChats', out);
  }

  newChat(connId: string) {
    const c = this.chat(connId);
    if (c.jobId) void this.stop(connId);
    this.chats[connId] = { messages: [], sessionId: null, jobId: null };
    this.saveChats();
  }

  /** Runs one turn and fills `msg` as the answer arrives. */
  private async run(
    connId: string,
    prompt: string,
    msg: AiMessage,
    opts: { sqlOnly?: boolean; pageOnly?: boolean; sessionId?: string | null; schema?: string | null } = {},
  ): Promise<{ sessionId: string | null; failed: boolean }> {
    const schema = opts.schema ?? catalog.currentSchema(connId);
    if (connections.servers[connId] === undefined) await connections.ensureConnected(connId);
    let jobId: string;
    try {
      ({ jobId } = await rpc('aiAsk', { id: connId, schema: schema ?? undefined, prompt, sessionId: opts.sessionId ?? undefined, sqlOnly: opts.sqlOnly, pageOnly: opts.pageOnly }));
    } catch (e) {
      msg.events = [{ kind: 'error', text: String((e as Error).message ?? e) }];
      msg.running = false;
      return { sessionId: opts.sessionId ?? null, failed: true };
    }
    const chat = opts.sqlOnly ? null : this.chat(connId);
    if (chat) chat.jobId = jobId;
    let from = 0;
    let sessionId = opts.sessionId ?? null;
    for (;;) {
      await new Promise((r) => setTimeout(r, 160));
      let r;
      try {
        r = await rpc('aiPoll', { jobId, from });
      } catch (e) {
        msg.events = [...(msg.events ?? []), { kind: 'error', text: String((e as Error).message ?? e) }];
        break;
      }
      // The last text keeps growing; the answer resends it from `from`.
      msg.events = [...(msg.events ?? []).slice(0, from), ...r.events];
      from = r.next;
      if (r.sessionId) sessionId = r.sessionId;
      if (r.done) break;
    }
    msg.running = false;
    if (chat) chat.jobId = null;
    return { sessionId, failed: (msg.events ?? []).some((e) => e.kind === 'error') };
  }

  /** One answer about a file, apart from the conversations: no tools and no database. */
  async writeProgram(prompt: string, started: (stop: () => void) => void = () => {}): Promise<string> {
    const { jobId } = await rpc('aiProgram', { prompt });
    let stopped = false;
    started(() => {
      stopped = true;
      void rpc('aiCancel', { jobId }).catch(() => {});
    });
    let events: AiMessage['events'] = [];
    for (let from = 0; ; ) {
      await new Promise((r) => setTimeout(r, 200));
      const r = await rpc('aiPoll', { jobId, from });
      events = [...events.slice(0, from), ...r.events];
      from = r.next;
      if (r.done) break;
    }
    if (stopped) throw new Error(tr('Você parou o Claude.', 'You stopped Claude.'));
    const bad = events.find((e) => e.kind === 'error');
    if (bad) throw new Error(bad.text);
    return events.filter((e) => e.kind === 'text').map((e) => e.text).join('');
  }

  /** Sends a message in the panel's conversation. */
  /** With `page`, the message says more than what is shown, and is about the person's own queries. */
  async ask(connId: string, text: string, page?: { prompt: string; given: Given }) {
    const prompt = text.trim();
    const chat = this.chat(connId);
    if (!prompt || chat.jobId) return;
    chat.messages.push({ role: 'user', text: prompt, at: Date.now(), ...(page && { given: page.given }) });
    chat.messages.push({ role: 'assistant', events: [], running: true, at: Date.now() });
    const msg = chat.messages[chat.messages.length - 1];
    // A page for given queries starts apart: what the conversation read before stays out of it.
    const r = await this.run(connId, page?.prompt ?? prompt, msg, page ? { pageOnly: true } : { sessionId: chat.sessionId, pageOnly: chat.pageOnly });
    if (page) chat.pageOnly = true;
    // A conversation Claude Code no longer has starts over.
    if (r.failed && chat.sessionId && (msg.events ?? []).some((e) => e.text.includes(tr('Comece uma conversa nova', 'Start a new conversation')))) chat.sessionId = null;
    else chat.sessionId = r.sessionId;
    this.saveChats();
  }

  async stop(connId: string) {
    const id = this.chats[connId]?.jobId;
    if (id) await rpc('aiCancel', { jobId: id }).catch(() => {});
  }

  /** Opens the panel with a query from the editor ready to ask about. */
  about(connId: string, sql: string, question = '') {
    const block = '```sql\n' + sql.trim() + '\n```\n';
    this.draft[connId] = question ? `${question}\n\n${block}` : `${block}\n`;
    ui.toggleAi(true);
  }

  /** Asks about a failed statement straight away. */
  explainError(connId: string, sql: string, error: string) {
    ui.toggleAi(true);
    void this.ask(connId, tr(`Este comando deu erro:\n\n\`\`\`sql\n${sql.trim()}\n\`\`\`\n\nErro: ${error}\n\nO que está errado e como corrigir?`, `This command gave an error:\n\n\`\`\`sql\n${sql.trim()}\n\`\`\`\n\nError: ${error}\n\nWhat is wrong and how do I fix it?`));
  }

  /** Puts SQL from the assistant into the active editor of that connection, or a new one. */
  useSql(connId: string, sql: string, where: 'insert' | 'new') {
    const t = workspace.activeTab;
    if (where === 'insert' && t && t.kind === 'sql' && t.connId === connId) {
      t.aiInsert = sql;
      return;
    }
    workspace.newSqlTab(connId, sql, catalog.currentSchema(connId));
  }

  /** The editor's `@ai`: writes the SQL for a request. Resolves to the SQL, or null. */
  async sql(connId: string, request: string, schema: string | null): Promise<{ sql: string | null; message: string | null }> {
    const msg: AiMessage = { role: 'assistant', events: [], running: true, at: Date.now() };
    await this.run(connId, request, msg, { sqlOnly: true, schema });
    const text = (msg.events ?? []).filter((e) => e.kind === 'text').map((e) => e.text).join('');
    const err = (msg.events ?? []).find((e) => e.kind === 'error');
    return { sql: firstSql(text) ?? (err ? null : text.trim() || null), message: err?.text ?? null };
  }
}

export const assistant = new Assistant();
