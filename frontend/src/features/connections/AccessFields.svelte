<script lang="ts">
  /** What the connection needs besides user and password: certificates, a proxy or Kerberos. */
  import { tr } from '../../lib/i18n';
  import type { KerberosConfig } from '../../api/generated/KerberosConfig';
  import type { ProxyConfig } from '../../api/generated/ProxyConfig';
  import type { SslFiles } from '../../api/generated/SslFiles';
  import FileField from './FileField.svelte';

  let {
    ssl = $bindable(),
    proxy = $bindable(),
    kerberos = $bindable(),
    hadSecret = false,
    client = true,
  }: { ssl?: SslFiles; proxy?: ProxyConfig; kerberos?: KerberosConfig; hadSecret?: boolean; client?: boolean } = $props();
</script>

<fieldset>
  {#if ssl}
    <legend>{tr('Certificados', 'Certificates')}</legend>
    <FileField label={tr('Autoridade que assinou o do servidor', "Authority that signed the server's")} bind:value={ssl.ca} placeholder="ca.pem" hint={tr('Só se este computador ainda não a conhece.', "Only if this computer doesn't know it yet.")} />
    {#if client}
      <FileField label={tr('Seu certificado', 'Your certificate')} bind:value={ssl.cert} placeholder="client-cert.pem" required={!!ssl.key} />
      <FileField label={tr('Chave do seu certificado', 'Key of your certificate')} bind:value={ssl.key} placeholder="client-key.pem" required={!!ssl.cert} hint={tr('Os dois só se o servidor pedir. Arquivos no formato PEM.', 'Both only if the server asks. Files in PEM format.')} />
    {/if}
  {:else if proxy}
    <legend>Proxy</legend>
    <div class="seg" role="radiogroup" aria-label={tr('Tipo de proxy', 'Kind of proxy')}>
      {#each [['socks5', 'SOCKS5'], ['http', 'HTTP']] as const as [id, name] (id)}
        <button type="button" role="radio" aria-checked={proxy.kind === id} class:on={proxy.kind === id} onclick={() => proxy && (proxy.kind = id)}>{name}</button>
      {/each}
    </div>
    <label><span>{tr('Servidor do proxy', 'Proxy server')}</span><input class="input mono" bind:value={proxy.host} required /></label>
    <label><span>{tr('Porta', 'Port')}</span><input class="input mono" type="number" bind:value={proxy.port} min="1" max="65535" placeholder={proxy.kind === 'http' ? '8080' : '1080'} /></label>
    <label><span>{tr('Usuário', 'User')}</span><input class="input mono" bind:value={proxy.user} autocomplete="off" placeholder={tr('se o proxy pedir', 'if the proxy asks')} /></label>
    <label><span>{tr('Senha', 'Password')}</span><input class="input mono" type="password" bind:value={proxy.password} disabled={!proxy.user} autocomplete="new-password" placeholder={hadSecret ? tr('Em branco mantém a salva', 'Blank keeps the saved one') : ''} /></label>
  {:else if kerberos}
    <legend>Kerberos</legend>
    <label class="full"><span>{tr('Quem entra', 'Who logs in')}</span><input class="input mono" bind:value={kerberos.principal} autocomplete="off" required={!!kerberos.keytab} placeholder={tr('em branco usa o tíquete de quem fez kinit', 'blank uses the ticket of who ran kinit')} /></label>
    <FileField label={tr('Arquivo da chave (keytab)', 'Key file (keytab)')} bind:value={kerberos.keytab} placeholder="ana.keytab" hint={tr('Sem ele, usa o tíquete feito com kinit.', 'Without it, the ticket made with kinit is used.')} />
    <FileField label="krb5.conf" bind:value={kerberos.conf} placeholder={tr('o do sistema', "the system's")} />
  {/if}
</fieldset>

<style>
  fieldset {
    display: grid;
    grid-template-columns: 1fr 1fr;
    grid-column: 1 / -1;
    gap: 12px 14px;
    min-width: 0;
    margin: -4px 0 2px;
    padding: 14px;
    border: 1px solid var(--line);
    border-radius: 10px;
    background: color-mix(in srgb, var(--bg) 55%, transparent);
  }
  legend {
    position: absolute;
    width: 1px;
    height: 1px;
    overflow: hidden;
    clip: rect(0 0 0 0);
  }
  label {
    display: grid;
    gap: 5px;
  }
  .full,
  .seg {
    grid-column: 1 / -1;
  }
  label span {
    font-size: 12px;
    font-weight: 600;
    color: var(--muted);
  }
  .mono {
    font-family: var(--mono);
  }
  .seg {
    display: inline-flex;
    justify-self: start;
    padding: 2px;
    border: 1px solid var(--line);
    border-radius: 8px;
    background: var(--panel-2);
  }
  .seg button {
    padding: 5px 12px;
    border: 0;
    border-radius: 6px;
    background: none;
    color: var(--muted);
    font: inherit;
    font-size: 12.5px;
    cursor: pointer;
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
</style>
