import { invoke } from "@tauri-apps/api/core";
import {
  type CSSProperties,
  useCallback,
  useEffect,
  useRef,
  useState,
} from "react";
import { rememberTheme, themes, type Theme } from "./appearance";
import { ConnectionDiagnostics } from "./ConnectionDiagnostics";
import { LibraryQr } from "./LibraryQr";

type Item = {
  id: string;
  name: string;
  size: number;
  shared: boolean;
  available: boolean;
};
type Secret = { name: string; link: string | null };
type Snapshot = {
  ready: boolean;
  items: Item[];
  address: string | null;
  origin: string | null;
  https: "disabled" | "configured" | "invalid";
  secret: Secret | null;
  network: { ip: string | null; port: number };
  reconnecting: boolean;
  recovery_notice: string | null;
  devices: { id: string; expires_at: number }[];
};
type Selection = { selected: number; errors: string[] };
type Invite = {
  pin: string;
  link: string;
  expires_in: number;
  remaining_ms: number;
};

function formatSize(bytes: number) {
  const unit = new Intl.NumberFormat("pt-BR", { maximumFractionDigits: 1 });
  if (bytes < 1000) return `${bytes} B`;
  if (bytes < 1_000_000) return `${unit.format(bytes / 1000)} kB`;
  if (bytes < 1_000_000_000) return `${unit.format(bytes / 1_000_000)} MB`;
  return `${unit.format(bytes / 1_000_000_000)} GB`;
}

function errorText(error: unknown) {
  return typeof error === "string"
    ? error
    : "Não foi possível concluir a ação.";
}

function isSettings() {
  return location.hash === "#configuracoes";
}

export function App({ initialTheme }: { initialTheme: Theme }) {
  const [snapshot, setSnapshot] = useState<Snapshot>();
  const [settings, setSettings] = useState(isSettings);
  const [theme, setTheme] = useState(initialTheme);
  const requestedTheme = useRef(initialTheme);
  const [search, setSearch] = useState("");
  const [sharingOnly, setSharingOnly] = useState(false);
  const [ip, setIp] = useState("");
  const ipEdited = useRef(false);
  const loadedNetwork = useRef(false);
  const [manualIp, setManualIp] = useState(false);
  const [detectingIp, setDetectingIp] = useState(false);
  const [port, setPort] = useState("8787");
  const [invite, setInvite] = useState<Invite>();
  const [busy, setBusy] = useState(false);
  const [message, setMessage] = useState("");
  const [error, setError] = useState("");
  const linkField = useRef<HTMLInputElement>(null);
  const addressField = useRef<HTMLInputElement>(null);
  const secretField = useRef<HTMLInputElement>(null);
  const address = snapshot?.address ?? null;
  const origin = snapshot?.origin ?? null;
  const reconnecting = snapshot?.reconnecting ?? false;
  const secret = snapshot?.secret ?? null;
  const items = snapshot?.items ?? [];
  const visible = items.filter(
    (item) =>
      (!sharingOnly || (item.shared && item.available)) &&
      item.name
        .toLocaleLowerCase("pt-BR")
        .includes(search.trim().toLocaleLowerCase("pt-BR")),
  );

  const refresh = useCallback(async () => {
    const current = await invoke<Snapshot>("snapshot");
    setSnapshot(current);
    if (current.ready && !loadedNetwork.current) {
      loadedNetwork.current = true;
      ipEdited.current = current.network.ip !== null;
      setManualIp(ipEdited.current);
      setIp(current.network.ip ?? "");
      setPort(String(current.network.port));
    }
    setInvite((previous) =>
      current.origin && previous?.link.startsWith(`${current.origin}/`)
        ? previous
        : undefined,
    );
  }, []);

  useEffect(() => {
    if (!address || busy) return;
    let active = true;
    let timer = 0;
    let lastLink: string | undefined;
    async function readPairing() {
      try {
        const current = await invoke<Invite | null>("current_pairing");
        if (active) {
          setInvite(current ?? undefined);
          if (current?.link !== lastLink) {
            lastLink = current?.link;
            await refresh();
          }
          if (active && current) timer = window.setTimeout(readPairing, 900);
        }
      } catch (error) {
        if (active) {
          setError(errorText(error));
          timer = window.setTimeout(readPairing, 3000);
        }
      }
    }
    void readPairing();
    return () => {
      active = false;
      window.clearTimeout(timer);
    };
  }, [address, busy, refresh]);

  useEffect(() => {
    const update = () => {
      void refresh().catch((error: unknown) => setError(errorText(error)));
    };
    const route = () => setSettings(isSettings());
    update();
    window.addEventListener("hashchange", route);
    window.addEventListener("focus", update);
    window.addEventListener("skipsharer-refresh", update);
    return () => {
      window.removeEventListener("hashchange", route);
      window.removeEventListener("focus", update);
      window.removeEventListener("skipsharer-refresh", update);
    };
  }, [refresh]);

  useEffect(() => {
    if (!secret) return;
    const timer = window.setTimeout(() => {
      void refresh().catch((error: unknown) => setError(errorText(error)));
    }, 2500);
    return () => window.clearTimeout(timer);
  }, [refresh, secret]);

  const detectIp = useCallback(async () => {
    setDetectingIp(true);
    try {
      const detected = await invoke<string | null>("suggest_lan_ip");
      if (!ipEdited.current) setIp(detected ?? "");
    } catch (error) {
      if (!ipEdited.current) setError(errorText(error));
    } finally {
      setDetectingIp(false);
    }
  }, []);

  useEffect(() => {
    if (snapshot?.ready && settings && !address && !reconnecting && !manualIp)
      void detectIp();
  }, [settings, snapshot?.ready, address, reconnecting, manualIp, detectIp]);

  async function run(action: () => Promise<void>) {
    setBusy(true);
    setMessage("");
    setError("");
    try {
      await action();
      await refresh();
    } catch (error) {
      setError(errorText(error));
    } finally {
      setBusy(false);
    }
  }

  async function startPairing() {
    if (!address) {
      await startLan();
      await refresh();
    }
    setInvite(await invoke<Invite>("pairing_invite"));
  }

  function startLan() {
    return invoke<void>("start_server", {
      ip,
      port: Number(port),
      automatic: !manualIp,
    });
  }

  function chooseFiles() {
    void run(async () => {
      const result = await invoke<Selection>("choose_files");
      const accepted = result.selected - result.errors.length;
      if (accepted)
        setMessage(
          accepted === 1
            ? "1 arquivo na biblioteca."
            : `${accepted} arquivos na biblioteca.`,
        );
      if (result.errors.length) setError(result.errors.join(". "));
    });
  }

  async function copyLink(
    link: string,
    field: HTMLInputElement | null,
    confirmation = "Link copiado.",
  ) {
    try {
      if (navigator.clipboard) {
        await navigator.clipboard.writeText(link);
        setMessage(confirmation);
        return;
      }
    } catch {
      // Some WebView or OS policies require manual copying.
    }
    field?.focus();
    field?.select();
    setMessage("Pressione Ctrl+C para copiar.");
  }

  function changeTheme(nextTheme: Theme) {
    if (nextTheme === requestedTheme.current) return;
    requestedTheme.current = nextTheme;
    setTheme(nextTheme);

    const updatePalette = () => {
      if (requestedTheme.current === nextTheme) rememberTheme(nextTheme);
    };
    if (
      document.startViewTransition &&
      !window.matchMedia("(prefers-reduced-motion: reduce)").matches
    ) {
      document.startViewTransition(updatePalette);
    } else {
      updatePalette();
    }
  }

  return (
    <div className="app-shell">
      <aside className="sidebar">
        <div className="wordmark">
          <span className="brand-mark" aria-hidden="true" />
          SkipSharer
        </div>
        <nav aria-label="Aplicativo">
          <a href="#biblioteca" aria-current={!settings ? "page" : undefined}>
            Biblioteca
          </a>
          <a href="#configuracoes" aria-current={settings ? "page" : undefined}>
            Configurações
          </a>
        </nav>
        <span className={address ? "network online" : "network"}>
          <i key={address ? "online" : "paused"} aria-hidden="true" />
          {address
            ? "LAN ativa"
            : reconnecting
              ? "Reconectando à LAN"
              : "LAN pausada"}
        </span>
      </aside>
      <main className="workspace">
        <header className="workspace-title">
          <div>
            <h1>{settings ? "Configurações" : "Biblioteca"}</h1>
            <p>
              {settings
                ? "Personalize a aparência e configure o compartilhamento."
                : "Arquivos disponíveis para dispositivos pareados."}
            </p>
          </div>
          {!settings && (
            <button
              className="primary"
              disabled={busy || !snapshot?.ready}
              onClick={chooseFiles}
            >
              Adicionar arquivos
            </button>
          )}
        </header>
        {snapshot?.recovery_notice && (
          <p className="feedback" role="status">
            {snapshot.recovery_notice}
          </p>
        )}
        {error && (
          <p className="feedback error" role="alert">
            {error}
          </p>
        )}
        {message && (
          <p className="feedback" role="status">
            {message}
          </p>
        )}
        <div className="workspace-grid" key={settings ? "settings" : "library"}>
          {settings ? (
            <div className="settings-stack">
              <section
                className="library settings"
                aria-labelledby="appearance-title"
              >
                <h2 id="appearance-title">Aparência</h2>
                <fieldset className="theme-options">
                  <legend>Tema do aplicativo</legend>
                  <div className="theme-grid">
                    {themes.map(({ id, label }) => (
                      <label className="theme-option" key={id}>
                        <input
                          className="sr-only"
                          type="radio"
                          name="theme"
                          value={id}
                          checked={theme === id}
                          onChange={() => changeTheme(id)}
                        />
                        <span className="theme-tile">
                          <span
                            className="theme-sample"
                            data-palette={id}
                            aria-hidden="true"
                          />
                          <span>{label}</span>
                        </span>
                      </label>
                    ))}
                  </div>
                </fieldset>
              </section>
              <section
                className="library settings"
                aria-labelledby="network-title"
              >
                <h2 id="network-title">Rede local</h2>
                <p>
                  No modo automático, o servidor acompanha mudanças de IP. Edite
                  o endereço para fixá-lo. As preferências são salvas ao
                  iniciar.
                </p>
                {origin && (
                  <p role="status">
                    Servidor ativo em <code>{origin}</code>.
                  </p>
                )}
                {reconnecting && (
                  <p role="status">Tentando restabelecer o servidor LAN.</p>
                )}
                <form
                  onSubmit={(event) => {
                    event.preventDefault();
                    void run(startLan);
                  }}
                >
                  <label>
                    Endereço IP do PC
                    <input
                      value={ip}
                      onChange={(event) => {
                        ipEdited.current = true;
                        setManualIp(true);
                        setIp(event.target.value);
                      }}
                      disabled={Boolean(address) || reconnecting}
                      placeholder="192.168.1.20"
                      required={manualIp}
                    />
                  </label>
                  {!address && !reconnecting && (
                    <button
                      className="secondary"
                      type="button"
                      disabled={detectingIp || busy}
                      onClick={() => {
                        ipEdited.current = false;
                        setManualIp(false);
                        setError("");
                        void detectIp();
                      }}
                    >
                      {detectingIp ? "Detectando IP…" : "Usar IP automático"}
                    </button>
                  )}
                  <label>
                    Porta
                    <input
                      type="number"
                      min="1"
                      max="65535"
                      value={port}
                      onChange={(event) => setPort(event.target.value)}
                      disabled={Boolean(address) || reconnecting}
                      required
                    />
                  </label>
                  {address || reconnecting ? (
                    <button
                      type="button"
                      className="secondary"
                      disabled={busy}
                      onClick={() => void run(() => invoke("stop_server"))}
                    >
                      Parar servidor LAN
                    </button>
                  ) : (
                    <button
                      className="primary"
                      disabled={busy || !snapshot?.ready}
                    >
                      Iniciar compartilhamento
                    </button>
                  )}
                </form>
              </section>
              <section
                className="library settings"
                aria-labelledby="https-title"
              >
                <h2 id="https-title">Segurança da conexão</h2>
                {snapshot?.https === "configured" ? (
                  <p>
                    HTTPS configurado. O navegador precisa confiar no
                    certificado e abrir pelo IP incluído nele.
                  </p>
                ) : snapshot?.https === "invalid" ? (
                  <p role="alert">
                    O certificado salvo está indisponível. Importe a cadeia e a
                    chave novamente.
                  </p>
                ) : (
                  <p>
                    O servidor usa HTTP. Importe um certificado confiável para
                    proteger o pareamento e os arquivos na rede.
                  </p>
                )}
                {(address || reconnecting) && (
                  <p>Pare o servidor LAN para alterar o modo de conexão.</p>
                )}
                <div className="https-actions">
                  <button
                    className="secondary"
                    disabled={
                      busy ||
                      !snapshot?.ready ||
                      Boolean(address) ||
                      reconnecting
                    }
                    onClick={() =>
                      void run(async () => {
                        if (await invoke<boolean>("import_https")) {
                          setMessage(
                            "HTTPS configurado. Ao iniciar, os pareamentos antigos de HTTP serão revogados.",
                          );
                        }
                      })
                    }
                  >
                    {snapshot?.https === "configured"
                      ? "Substituir certificado"
                      : "Importar certificado e chave"}
                  </button>
                  {snapshot?.https !== "disabled" && snapshot?.ready && (
                    <button
                      className="text-button"
                      disabled={busy || Boolean(address) || reconnecting}
                      onClick={() =>
                        void run(async () => {
                          await invoke("disable_https");
                          setMessage(
                            "HTTP selecionado. O servidor revogará os pareamentos de HTTPS ao iniciar.",
                          );
                        })
                      }
                    >
                      Voltar para HTTP
                    </button>
                  )}
                </div>
              </section>
            </div>
          ) : (
            <section className="library" aria-label="Arquivos">
              <div className="library-toolbar">
                <label className="search">
                  <span className="sr-only">Buscar arquivos</span>
                  <input
                    type="search"
                    value={search}
                    onChange={(event) => setSearch(event.target.value)}
                    placeholder="Buscar arquivos"
                  />
                </label>
                <select
                  aria-label="Filtrar arquivos"
                  value={sharingOnly ? "shared" : "all"}
                  onChange={(event) =>
                    setSharingOnly(event.target.value === "shared")
                  }
                >
                  <option value="all">Todos os itens</option>
                  <option value="shared">Compartilhando agora</option>
                </select>
                <span>
                  {visible.length}{" "}
                  {visible.length === 1 ? "arquivo" : "arquivos"}
                </span>
                {items.length > 0 && (
                  <button
                    className="text-button"
                    disabled={busy}
                    onClick={() =>
                      void run(async () => {
                        await invoke("revalidate_files");
                        setMessage("Disponibilidade dos arquivos atualizada.");
                      })
                    }
                  >
                    Verificar arquivos
                  </button>
                )}
              </div>
              {!snapshot?.ready && !error ? (
                <p className="empty">Carregando biblioteca…</p>
              ) : !visible.length ? (
                <div className="empty">
                  <span className="file-mark" aria-hidden="true" />
                  <h2>
                    {search || sharingOnly
                      ? "Nenhum resultado"
                      : "Nenhum arquivo adicionado"}
                  </h2>
                  <p>
                    {search || sharingOnly
                      ? "Experimente outro nome ou filtro."
                      : "Escolha no PC os arquivos que quer disponibilizar."}
                  </p>
                </div>
              ) : (
                <ul className="files">
                  {visible.map((item) => (
                    <li key={item.id}>
                      <span className="file-mark" aria-hidden="true" />
                      <span className="file-name" title={item.name}>
                        {item.name}
                        <small data-shared={item.available && item.shared}>
                          {item.available
                            ? item.shared
                              ? "Compartilhando"
                              : "Pausado"
                            : "Ausente"}
                        </small>
                      </span>
                      <span className="filesize">{formatSize(item.size)}</span>
                      <button
                        className="share-toggle"
                        aria-label={`${item.shared ? "Pausar" : "Retomar"} ${item.name}`}
                        disabled={busy}
                        onClick={() =>
                          void run(() =>
                            invoke("set_shared", {
                              id: item.id,
                              shared: !item.shared,
                            }),
                          )
                        }
                      >
                        {item.shared ? "Pausar" : "Retomar"}
                      </button>
                      <button
                        className="text-button"
                        aria-label={`Remover ${item.name}`}
                        disabled={busy}
                        onClick={() =>
                          void run(() => invoke("remove_file", { id: item.id }))
                        }
                      >
                        Remover
                      </button>
                    </li>
                  ))}
                </ul>
              )}
            </section>
          )}
          <div className="settings-stack">
            <section className="connection" aria-labelledby="connection-title">
              <h2 id="connection-title">Parear aparelho</h2>
              {origin ? (
                <>
                  <div className="copy-link">
                    <label>
                      Endereço da biblioteca
                      <input
                        ref={addressField}
                        value={origin}
                        readOnly
                        onFocus={(event) => event.target.select()}
                      />
                    </label>
                    <button
                      className="secondary"
                      type="button"
                      onClick={() =>
                        void copyLink(
                          origin,
                          addressField.current,
                          "Endereço copiado.",
                        )
                      }
                    >
                      Copiar endereço
                    </button>
                  </div>
                  <LibraryQr key={origin} origin={origin} />
                  <p>
                    No navegador, toque em <strong>Iniciar pareamento</strong> e
                    digite o PIN do PC.
                  </p>
                  {invite && (
                    <>
                      <div className="pair-code">
                        <div className="pair-code-value" aria-live="polite">
                          <span>Código de pareamento</span>
                          <strong>{invite.pin}</strong>
                        </div>
                        <div
                          className="pair-timer"
                          key={invite.link}
                          style={
                            {
                              "--pair-progress": `${(360 * invite.remaining_ms) / (invite.expires_in * 1000)}deg`,
                            } as CSSProperties
                          }
                          aria-label="Tempo para renovar o código"
                        >
                          <span>{`${Math.floor(Math.ceil(invite.remaining_ms / 1000) / 60)}:${String(Math.ceil(invite.remaining_ms / 1000) % 60).padStart(2, "0")}`}</span>
                        </div>
                      </div>
                      <details className="pair-alternative">
                        <summary>Usar o link de pareamento</summary>
                        <div className="copy-link">
                          <label>
                            Link temporário
                            <input
                              ref={linkField}
                              value={invite.link}
                              readOnly
                              onFocus={(event) => event.target.select()}
                            />
                          </label>
                          <button
                            className="secondary"
                            onClick={() =>
                              void copyLink(invite.link, linkField.current)
                            }
                          >
                            Copiar link
                          </button>
                        </div>
                      </details>
                    </>
                  )}
                  <button
                    className={invite ? "secondary" : "primary"}
                    disabled={busy}
                    onClick={() =>
                      void run(
                        invite
                          ? async () => {
                              await invoke("close_pairing");
                              setInvite(undefined);
                            }
                          : startPairing,
                      )
                    }
                  >
                    {invite ? "Encerrar pareamento" : "Iniciar pareamento"}
                  </button>
                </>
              ) : (
                <>
                  <p>
                    {reconnecting
                      ? "Aguardando a reconexão do servidor LAN."
                      : "Conecte o outro aparelho à mesma rede e inicie o pareamento."}
                  </p>
                  <button
                    className="primary"
                    disabled={busy || !snapshot?.ready || reconnecting}
                    onClick={() => void run(startPairing)}
                  >
                    Iniciar pareamento
                  </button>
                </>
              )}
              {snapshot?.ready && (
                <details className="pair-alternative">
                  <summary>
                    Aparelhos pareados ({snapshot.devices.length})
                  </summary>
                  {snapshot.devices.length ? (
                    <>
                      <ul className="paired-devices">
                        {snapshot.devices.map((device) => {
                          const label = `Navegador ${device.id.slice(0, 8)}`;
                          return (
                            <li key={device.id}>
                              <span>
                                <strong>{label}</strong>
                                <small>
                                  Válido até{" "}
                                  {new Date(
                                    device.expires_at * 1000,
                                  ).toLocaleDateString("pt-BR")}
                                </small>
                              </span>
                              <button
                                className="text-button"
                                disabled={busy}
                                aria-label={`Revogar ${label}`}
                                onClick={() =>
                                  void run(async () => {
                                    await invoke("revoke_device", {
                                      id: device.id,
                                    });
                                    setMessage("Acesso do aparelho revogado.");
                                  })
                                }
                              >
                                Revogar
                              </button>
                            </li>
                          );
                        })}
                      </ul>
                      <button
                        className="text-button"
                        disabled={busy}
                        onClick={() =>
                          void run(async () => {
                            await invoke("revoke_devices");
                            setInvite(undefined);
                            setMessage("Acessos revogados.");
                          })
                        }
                      >
                        Revogar acessos
                      </button>
                    </>
                  ) : (
                    <p className="paired-empty">Nenhum navegador pareado.</p>
                  )}
                </details>
              )}
              <ConnectionDiagnostics
                key={`${origin ?? ""}|${reconnecting}|${snapshot?.https ?? ""}`}
                ready={snapshot?.ready ?? false}
              />
            </section>
            {!settings && address && (
              <section className="connection" aria-labelledby="secret-title">
                <h2 id="secret-title">Envio secreto</h2>
                {secret ? (
                  <>
                    <p className="secret-name">
                      <strong>{secret.name}</strong>
                    </p>
                    {secret.link ? (
                      <div className="copy-link">
                        <label>
                          Link exclusivo
                          <input
                            ref={secretField}
                            value={secret.link}
                            readOnly
                            onFocus={(event) => event.target.select()}
                          />
                        </label>
                        <button
                          className="secondary"
                          onClick={() => {
                            if (secret.link)
                              void copyLink(secret.link, secretField.current);
                          }}
                        >
                          Copiar link exclusivo
                        </button>
                      </div>
                    ) : (
                      <p>O destinatário abriu o link. Aguardando o download.</p>
                    )}
                    <button
                      className="text-button"
                      disabled={busy}
                      onClick={() => void run(() => invoke("cancel_secret"))}
                    >
                      Cancelar envio
                    </button>
                  </>
                ) : (
                  <>
                    <p>
                      Envie um arquivo fora da biblioteca. O primeiro aparelho
                      que abrir o link poderá baixá-lo.
                    </p>
                    <button
                      className="secondary"
                      disabled={busy}
                      onClick={() => void run(() => invoke("choose_secret"))}
                    >
                      Escolher arquivo secreto
                    </button>
                  </>
                )}
              </section>
            )}
          </div>
        </div>
      </main>
    </div>
  );
}
