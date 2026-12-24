<script lang="ts">
  /** The way to the server: an SSH tunnel and a proxy. */
  import { isTauri } from '../../api';
  import type { ProxyConfig } from '../../api/generated/ProxyConfig';
  import type { SshConfig } from '../../api/generated/SshConfig';
  import Icon from '../../components/Icon.svelte';
  import { tr } from '../../lib/i18n';
  import AccessFields from './AccessFields.svelte';

  let {
    ssh = $bindable(),
    sshOn = $bindable(),
    sshAuth = $bindable(),
    jumpOn = $bindable(),
    proxy = $bindable(),
    proxyOn = $bindable(),
    user,
    hadSshSecret,
    hadProxySecret,
  }: {
    ssh: SshConfig;
    sshOn: boolean;
    sshAuth: 'password' | 'key' | 'agent';
    jumpOn: boolean;
    proxy: ProxyConfig;
    proxyOn: boolean;
    /** The database's user, which is also the one of the tunnel when that is empty. */
    user: string;
    hadSshSecret: boolean;
    hadProxySecret: boolean;
  } = $props();

  async function browseKey() {
    if (!isTauri) return;
    const { open } = await import('@tauri-apps/plugin-dialog');
    const f = await open({ multiple: false, title: tr('Chave privada SSH', 'SSH private key') });
    if (typeof f === 'string') ssh.keyFile = f;
  }
</script>

<div class="grid">
  <label class="check full">
    <input type="checkbox" bind:checked={sshOn} />
    <span>{tr('Conectar por um túnel SSH', 'Connect through an SSH tunnel')}<small>{tr('Para bancos que só aceitam conexões de dentro da rede, através de um servidor de acesso.', 'For databases that only accept connections from inside the network, through an access server.')}</small></span>
  </label>
  {#if sshOn}
    <fieldset class="full ssh">
      <legend class="sr">{tr('Túnel SSH', 'SSH tunnel')}</legend>
      <label class="host">
        <span>{tr('Servidor SSH', 'SSH server')}</span>
        <input class="input mono" bind:value={ssh.host} placeholder={tr('bastiao.empresa.com', 'bastion.company.com')} required />
      </label>
      <label class="port">
        <span>{tr('Porta', 'Port')}</span>
        <input class="input mono" type="number" bind:value={ssh.port} min="1" max="65535" />
      </label>
      <label class="full">
        <span>{tr('Usuário SSH', 'SSH user')}</span>
        <input class="input mono" bind:value={ssh.user} autocomplete="off" placeholder={user ? tr(`${user} (o mesmo do banco)`, `${user} (same as the database)`) : tr('o mesmo do banco', 'same as the database')} />
      </label>
      <div class="full seg" role="radiogroup" aria-label={tr('Como entrar no servidor SSH', 'How to log in to the SSH server')}>
        <button type="button" role="radio" aria-checked={sshAuth === 'password'} class:on={sshAuth === 'password'} onclick={() => (sshAuth = 'password')}>{tr('Senha', 'Password')}</button>
        <button type="button" role="radio" aria-checked={sshAuth === 'key'} class:on={sshAuth === 'key'} onclick={() => (sshAuth = 'key')}>{tr('Chave privada', 'Private key')}</button>
        <button type="button" role="radio" aria-checked={sshAuth === 'agent'} class:on={sshAuth === 'agent'} onclick={() => (sshAuth = 'agent')}>{tr('Agente SSH', 'SSH agent')}</button>
      </div>
      {#if sshAuth === 'password'}
        <label class="full">
          <span>{tr('Senha SSH', 'SSH password')}</span>
          <input class="input mono" type="password" bind:value={ssh.password} autocomplete="new-password" placeholder={hadSshSecret ? tr('Deixe em branco para manter a salva', 'Leave blank to keep the saved one') : ''} />
        </label>
      {:else if sshAuth === 'agent'}
        <p class="full hint">{tr('Usa as chaves já carregadas no agente deste computador (ssh-agent, 1Password, KeePassXC…).', 'Uses the keys already loaded in this computer\'s agent (ssh-agent, 1Password, KeePassXC…).')}</p>
      {:else}
        <label class="full">
          <span>{tr('Arquivo da chave', 'Key file')}</span>
          <div class="row">
            <input class="input mono" bind:value={ssh.keyFile} placeholder="~/.ssh/id_ed25519" required />
            {#if isTauri}<button type="button" class="btn" onclick={browseKey}>{tr('Escolher…', 'Browse…')}</button>{/if}
          </div>
        </label>
        <label class="full">
          <span>{tr('Senha da chave', 'Key password')}</span>
          <input class="input mono" type="password" bind:value={ssh.passphrase} autocomplete="new-password" placeholder={hadSshSecret ? tr('Deixe em branco para manter a salva', 'Leave blank to keep the saved one') : tr('Só se a chave tiver uma', 'Only if the key has one')} />
        </label>
      {/if}
      <label class="check full">
        <input type="checkbox" bind:checked={jumpOn} />
        <span>{tr('Passar antes por outro servidor SSH', 'Go through another SSH server first')}<small>{tr('Com a mesma senha, chave ou agente.', 'With the same password, key or agent.')}</small></span>
      </label>
      {#if jumpOn && ssh.jump}
        <label><span>{tr('Primeiro servidor', 'First server')}</span><input class="input mono" bind:value={ssh.jump.host} required /></label>
        <label><span>{tr('Porta', 'Port')}</span><input class="input mono" type="number" bind:value={ssh.jump.port} min="1" max="65535" /></label>
        <label class="full"><span>{tr('Usuário nele', 'User on it')}</span><input class="input mono" bind:value={ssh.jump.user} autocomplete="off" placeholder={tr('o mesmo', 'the same')} /></label>
      {/if}
      <div class="full hostkey">
        {#if ssh.hostKey}
          <Icon name="lock" size={13} />
          <span>{tr('Chave do servidor conferida:', 'Server key verified:')} <code>{ssh.hostKey}</code></span>
          <button type="button" class="btn ghost small" title={tr('Use se o servidor trocou de chave de propósito', 'Use this if the server changed its key on purpose')} onclick={() => (ssh.hostKey = null)}>{tr('Esquecer', 'Forget')}</button>
        {:else}
          <Icon name="info" size={13} />
          <span>{tr('A chave do servidor fica guardada na primeira conexão. Se ela mudar depois, o Sonda avisa e não conecta.', "The server key is saved on the first connection. If it changes later, Sonda warns you and doesn't connect.")}</span>
        {/if}
      </div>
    </fieldset>
  {/if}
  <label class="check full">
    <input type="checkbox" bind:checked={proxyOn} />
    <span>{tr('Sair por um proxy', 'Go out through a proxy')}<small>{sshOn ? tr('O servidor SSH é alcançado pelo proxy.', 'The SSH server is reached through the proxy.') : tr('Para redes em que só o proxy chega ao banco.', 'For networks where only the proxy reaches the database.')}</small></span>
  </label>
  {#if proxyOn}<AccessFields bind:proxy hadSecret={hadProxySecret} />{/if}
</div>

<style>
  .ssh {
    display: grid;
    grid-template-columns: 1fr 1fr;
    gap: 12px 14px;
    margin: -4px 0 2px;
    padding: 14px;
    border: 1px solid var(--line);
    border-radius: 10px;
    background: color-mix(in srgb, var(--bg) 55%, transparent);
    min-width: 0;
    animation: open 0.18s ease-out;
  }
  .ssh > label:not(.check) {
    display: grid;
    gap: 5px;
  }
  .ssh > label:not(.check) > span:first-child {
    font-size: 12px;
    font-weight: 600;
    color: var(--muted);
  }
  .ssh .host {
    grid-column: span 1;
  }
  .sr {
    position: absolute;
    width: 1px;
    height: 1px;
    overflow: hidden;
    clip: rect(0 0 0 0);
  }
  .seg {
    display: inline-flex;
    justify-self: start;
    padding: 2px;
    border-radius: 8px;
    background: var(--panel-2);
    border: 1px solid var(--line);
  }
  .seg button {
    border: 0;
    background: none;
    color: var(--muted);
    font: inherit;
    font-size: 12.5px;
    padding: 5px 12px;
    border-radius: 6px;
    cursor: pointer;
  }
  .seg button:hover {
    color: var(--ink);
  }
  .seg button.on {
    background: var(--panel);
    color: var(--ink);
    box-shadow: 0 0 0 1px var(--line);
  }
  .seg button:focus-visible {
    outline: 2px solid var(--accent);
    outline-offset: 1px;
  }
  .hostkey {
    display: flex;
    align-items: center;
    gap: 8px;
    font-size: 12px;
    color: var(--muted);
    line-height: 1.4;
  }
  .hostkey :global(svg) {
    flex: none;
  }
  .hostkey span {
    flex: 1;
    min-width: 0;
  }
  .hostkey code {
    font-family: var(--mono);
    font-size: 11.5px;
    color: var(--ink);
    word-break: break-all;
  }
  .btn.small {
    padding: 3px 8px;
    font-size: 12px;
  }
  @keyframes open {
    from {
      opacity: 0;
      transform: translateY(-4px);
    }
  }
  @media (prefers-reduced-motion: reduce) {
    .ssh {
      animation: none;
    }
  }
  .grid {
    display: grid;
    grid-template-columns: 1fr 1fr;
    gap: 14px;
  }
  .full {
    grid-column: 1 / -1;
  }
  .grid > label:not(.check) {
    display: grid;
    gap: 5px;
  }
  .grid > label > span:first-child {
    font-size: 12px;
    font-weight: 600;
    color: var(--muted);
  }
  .host {
    grid-column: 1;
  }
  .row {
    display: flex;
    gap: 8px;
  }
  .row input {
    flex: 1;
  }
  .check {
    display: flex;
    gap: 10px;
    align-items: flex-start;
    cursor: pointer;
    font-size: 13px;
  }
  .check input {
    margin-top: 3px;
    accent-color: var(--accent);
    width: 15px;
    height: 15px;
  }
  .check small {
    display: block;
    color: var(--muted);
    font-size: 11.5px;
    margin-top: 1px;
  }
  .mono {
    font-family: var(--mono);
  }
  .hint {
    color: var(--muted);
    font-size: 11.5px;
  }
  @media (max-width: 620px) {
    .grid {
      grid-template-columns: 1fr;
    }
  }
</style>
