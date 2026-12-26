# Project instructions

## Language

Everything public on GitHub is written in English, even when the conversation with the maintainer is in Portuguese:

- commit messages, pull requests, issues and release notes;
- the repository description and topics;
- `README.md` and new files in `docs/`.

Brazilian Portuguese is kept in two places, next to English:

- **`README.pt-BR.md`**: the translation of `README.md`. Each file links to the other at the top. When you change one, change the other in the same commit.
- **The app interface**: it follows the system language, Portuguese or English. Every text shown to the user needs both versions, side by side: `tr("Salvar", "Save")` in TypeScript and Rust, or `trf!("Porta {port}", "Port {port}")` in Rust when it has values. The helpers are in `frontend/src/lib/i18n.ts` and `crates/core/src/i18n.rs`. Use `locale` for dates and numbers. Never compare against a translated text to make decisions. The assistant's database tools (descriptions and replies to Claude, in `crates/core/src/mcp.rs`) are always in English, without `tr`.

If `README.md` is still in Portuguese, don't mix languages in it. Move the text to `README.pt-BR.md` and write the English `README.md` when the maintainer asks, and always before the repository becomes public.

Don't rewrite old commits or translate existing code comments just to change their language.

## Architecture

- Follow the layers described in the README: dependencies point inward, from `service/` and `infrastructure/` to `application/` and `domain/` in `crates/core/src`. `domain/` and `application/` never use sqlx, reqwest, russh, the keychain, the disk or processes directly; they reach databases through the traits in `application/ports.rs`. `crates/core/tests/architecture.rs` checks it.
- Concrete implementations are chosen only in `service/`. A new RPC method is declared once in `service/rpc.rs`; its parameters live in `service/args.rs` or next to the use case.
- In the interface, screens call the backend only through `frontend/src/api/`, and each screen lives in its folder in `frontend/src/features/`.
- Imports go one way: `features` → `components` → `state` → `lib`. What differs from one database to another is a trait in `lib/traits.ts` or a function in `lib/sql/`, never a comparison with the name of a database in a screen. Rules that need no screen (what a change saves, the SQL written) are pure modules with their own tests. `frontend/src/architecture.test.ts` checks it, and the size of the files.
- A new flow that a person would notice breaking gets a browser test in `frontend/e2e`.

## Terminal tools (MCP)

- Everything the app does can be asked from the terminal, through the tools in `frontend/src/mcp/`. A new action, field or setting in the app needs its tool too, described in `tools.json`; a test checks that both match.
- Tool names, parameters, descriptions and replies to Claude are always in English, without `tr`. The confirmation window and the **Claude** panel follow the language of the interface.
- Reading is free. What is hard to undo, reaches someone else or runs code waits for the confirmation window, which shows exactly what will happen.
- Passwords, tokens and codes are typed in that window, and secrets in replies come as `‹hidden›`. Never send them to Claude.

## Commits and releases

- Every push to `main` that changes anything other than `.md` files or `docs/` builds and publishes a new version, and installed apps update themselves to it.
- The release notes are the message of the last commit in the push, so write it for users: what changed for them, in plain English.
- Commit messages follow Conventional Commits: `feat:`, `fix:`, `docs:`, `refactor:`, `test:`, `chore:` and so on, with `!` for breaking changes (`feat!:`). After the type, say what changed for users, because this line opens the release notes: `feat: open the folder picker where you added the last project`.
- For a change that doesn't affect the app (a license, for example), add `[skip ci]` to the commit message.
- Never commit tokens, passwords, keys or real server names, including in screenshots and examples.
- `.github/workflows/trevo.yml` looks for a new Trevo every day and, when it passes the tests, commits it to `main` and publishes. Now, without waiting: `gh workflow run trevo.yml`.
