/** What each change of an account does, with the question asked before it. */
import { tr } from '../../lib/i18n';
import { traits } from '../../lib/traits';
import type { DbUser } from '../../api/generated/DbUser';
import type { Privilege } from '../../api/generated/Privilege';
import type { UserChange } from '../../api/generated/UserChange';
import type { Dialect } from '../../api/types';

export interface AccountStep {
  change: UserChange;
  title: string;
  body: string;
  /** What to say when it is done. */
  done: string;
}

/** What the person fills in to change an account. */
export type AccountForm =
  | { kind: 'create'; name: string; host: string; password: string; login: boolean; options: string[] }
  | { kind: 'password'; password: string; again: string }
  | { kind: 'grant'; scope: string; object: string; privileges: string[]; grantable: boolean }
  | { kind: 'role'; role: string };

/** An account as people write it: MySQL's have the place they log in from. */
export const keyOf = (u: { name: string; host: string | null }) => (u.host ? `${u.name}@${u.host}` : u.name);
export const READ = ['SELECT', 'USAGE', 'CONNECT', 'SHOW VIEW', 'SHOW'];
export const WRITE = ['SELECT', 'INSERT', 'UPDATE', 'DELETE'];

/** What a filled form does; throws what is missing in it. */
export function stepOf(f: AccountForm, u: DbUser | null, dialect: Dialect): AccountStep | null {
  if (f.kind === 'create') return create(f, traits(dialect).accountHost);
  if (!u) return null;
  if (f.kind === 'password') return password(f, u);
  if (f.kind === 'grant') return grant(f, u);
  return join(f, u, dialect);
}
type Of<K> = Extract<AccountForm, { kind: K }>;

function create(f: Of<'create'>, hasHost: boolean): AccountStep {
  const host = hasHost ? f.host.trim() || '%' : null;
  const who = hasHost ? `${f.name}@${host}` : f.name;
  return {
    change: { action: 'create', name: f.name.trim(), host, password: f.password || null, login: f.login, options: f.options },
    title: f.login ? tr(`Criar a conta ${who}?`, `Create the account ${who}?`) : tr(`Criar o papel ${who}?`, `Create the role ${who}?`),
    body: f.login
      ? tr(`${f.password ? 'A senha vai no comando, mas aparece escondida aqui e no histórico.' : 'Sem senha: confira se o servidor aceita entrar assim.'} Depois dê as permissões que ela precisa.`, `${f.password ? 'The password goes in the command, but it is hidden here and in the history.' : 'No password: check that the server accepts logging in this way.'} Then grant the permissions it needs.`)
      : tr('Um papel junta permissões. Dê permissões a ele e depois coloque as contas nele.', 'A role bundles permissions. Grant permissions to it and then add the accounts to it.'),
    done: f.login ? tr(`Conta ${who} criada.`, `Account ${who} created.`) : tr(`Papel ${who} criado.`, `Role ${who} created.`),
  };
}

function password(f: Of<'password'>, u: DbUser): AccountStep {
  if (f.password !== f.again) throw new Error(tr('As duas senhas não batem.', "The two passwords don't match."));
  return {
    change: { action: 'password', name: u.name, host: u.host, password: f.password },
    title: tr(`Trocar a senha de ${keyOf(u)}?`, `Change the password of ${keyOf(u)}?`),
    body: tr('Quem usa esta conta vai precisar da senha nova na próxima vez que entrar. Quem já está conectado continua.', 'Whoever uses this account will need the new password the next time they log in. Anyone already connected stays connected.'),
    done: tr(`Senha de ${keyOf(u)} trocada.`, `Password of ${keyOf(u)} changed.`),
  };
}

function grant(f: Of<'grant'>, u: DbUser): AccountStep {
  if (f.scope !== 'server' && !f.object.trim()) throw new Error(f.scope === 'table' ? tr('Escolha a tabela, como esquema.tabela.', 'Choose the table, as schema.table.') : tr('Escolha onde vale a permissão.', 'Choose where the permission applies.'));
  return {
    change: { action: 'grant', name: u.name, host: u.host, privileges: f.privileges, scope: f.scope, object: f.object.trim(), grantable: f.grantable, revoke: false },
    title: tr(`Dar permissão a ${keyOf(u)}?`, `Grant permission to ${keyOf(u)}?`),
    body: `${f.privileges.join(', ')} ${tr('em', 'on')} ${f.scope === 'server' ? tr('todo o servidor', 'the entire server') : f.object}.${f.grantable ? tr(' Ela também vai poder repassar essas permissões.', ' It will also be able to pass these permissions on.') : ''}`,
    done: tr(`Permissão dada a ${keyOf(u)}.`, `Permission granted to ${keyOf(u)}.`),
  };
}

function join(f: Of<'role'>, u: DbUser, dialect: Dialect): AccountStep {
  if (!f.role) throw new Error(tr('Escolha o papel.', 'Choose the role.'));
  return {
    change: { action: 'role', name: u.name, host: u.host, role: f.role, revoke: false },
    title: tr(`Colocar ${keyOf(u)} no papel ${f.role}?`, `Add ${keyOf(u)} to the role ${f.role}?`),
    body: traits(dialect).accountHost
      ? tr('No MySQL o papel só vale depois de ativado (SET ROLE ou papel padrão da conta).', "In MySQL the role only applies once it is activated (SET ROLE or the account's default role).")
      : tr('A conta passa a ter tudo o que o papel pode.', 'The account gets everything the role can do.'),
    done: tr(`${keyOf(u)} agora está em ${f.role}.`, `${keyOf(u)} is now in ${f.role}.`),
  };
}

export function revoke(p: Privilege, u: DbUser, dialect: Dialect): AccountStep {
  const scope = p.scope === 'schema' && traits(dialect).schemaIsDatabase ? 'database' : p.scope;
  return {
    change: { action: 'grant', name: u.name, host: u.host, privileges: p.privileges, scope, object: p.object, grantable: false, revoke: true },
    title: tr(`Tirar estas permissões de ${keyOf(u)}?`, `Remove these permissions from ${keyOf(u)}?`),
    body: tr(`${p.privileges.join(', ')} em ${p.object || 'todo o servidor'}. O que já está rodando com elas termina normalmente.`, `${p.privileges.join(', ')} on ${p.object || 'the entire server'}. Whatever is already running with them finishes normally.`),
    done: tr('Permissões tiradas.', 'Permissions removed.'),
  };
}

export function leave(role: string, u: DbUser): AccountStep {
  return {
    change: { action: 'role', name: u.name, host: u.host, role, revoke: true },
    title: tr(`Tirar ${keyOf(u)} do papel ${role}?`, `Remove ${keyOf(u)} from the role ${role}?`),
    body: tr('A conta perde o que vinha do papel.', 'The account loses what came from the role.'),
    done: tr(`${keyOf(u)} saiu de ${role}.`, `${keyOf(u)} left ${role}.`),
  };
}

export function drop(u: DbUser, dialect: Dialect): AccountStep {
  return {
    change: { action: 'drop', name: u.name, host: u.host, role: !u.canLogin },
    title: tr(`Apagar ${u.canLogin ? 'a conta' : 'o papel'} ${keyOf(u)}?`, `Delete ${u.canLogin ? 'the account' : 'the role'} ${keyOf(u)}?`),
    body: u.current
      ? tr('É a conta que esta conexão usa. Depois de apagada, você não consegue mais entrar com ela.', 'This is the account this connection uses. Once it is deleted, you can no longer log in with it.')
      : traits(dialect).guardsDependents
        ? tr('O PostgreSQL recusa se ela for dona de objetos ou tiver permissões em outros bancos. Nesse caso, passe os objetos para outra conta antes.', 'PostgreSQL refuses if it owns objects or has permissions in other databases. In that case, transfer the objects to another account first.')
        : tr('Quem estiver conectado com ela continua até sair, mas não entra de novo.', "Anyone connected with it stays until they leave, but can't log in again."),
    done: tr(`${keyOf(u)} apagada.`, `${keyOf(u)} deleted.`),
  };
}
