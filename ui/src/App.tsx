import { invoke } from "@tauri-apps/api/core";
import { useCallback, useEffect, useRef, useState } from "react";
import { rememberTheme, themes, type Theme } from "./appearance";

type Item = {
  id: string;
  name: string;
  size: number;
  shared: boolean;
  available: boolean;
};
type Snapshot = { items: Item[]; address: string | null };
type Selection = { selected: number; errors: string[] };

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
  const [port, setPort] = useState("8787");
  const [link, setLink] = useState("");
  const [busy, setBusy] = useState(false);
  const [message, setMessage] = useState("");
  const [error, setError] = useState("");
  const linkField = useRef<HTMLInputElement>(null);
  const address = snapshot?.address;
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
    if (!current.address) setLink("");
  }, []);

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
          {address ? "LAN ativa" : "LAN pausada"}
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
            <button className="primary" disabled={busy} onClick={chooseFiles}>
              Adicionar arquivos
            </button>
          )}
        </header>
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
                  Use o endereço IP do PC na mesma rede do celular. Em uma rede
                  confiável, você pode consultar o endereço com{" "}
                  <code>ipconfig</code>.
                </p>
                <form
                  onSubmit={(event) => {
                    event.preventDefault();
                    void run(() =>
                      invoke("start_server", { ip, port: Number(port) }),
                    );
                  }}
                >
                  <label>
                    Endereço IP do PC
                    <input
                      value={ip}
                      onChange={(event) => setIp(event.target.value)}
                      disabled={Boolean(address)}
                      placeholder="192.168.1.20"
                      required
                    />
                  </label>
                  <label>
                    Porta
                    <input
                      type="number"
                      min="1"
                      max="65535"
                      value={port}
                      onChange={(event) => setPort(event.target.value)}
                      disabled={Boolean(address)}
                      required
                    />
                  </label>
                  {address ? (
                    <button
                      type="button"
                      className="secondary"
                      disabled={busy}
                      onClick={() => void run(() => invoke("stop_server"))}
                    >
                      Pausar compartilhamento
                    </button>
                  ) : (
                    <button className="primary" disabled={busy}>
                      Iniciar compartilhamento
                    </button>
                  )}
                </form>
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
              </div>
              {!snapshot && !error ? (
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
                        {!item.available && <small>Ausente</small>}
                      </span>
                      <span className="filesize">{formatSize(item.size)}</span>
                      <button
                        className="share-toggle"
                        aria-pressed={item.shared}
                        aria-label={`Compartilhar ${item.name}`}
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
                        {item.shared ? "Compartilhando" : "Pausado"}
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
          <section className="connection" aria-labelledby="connection-title">
            <h2 id="connection-title">Conectar celular</h2>
            {address ? (
              <>
                <p className="address">{address}</p>
                <p>
                  Abra o link em um celular na mesma rede. Ele pode ser usado
                  uma vez e expira em 2 minutos.
                </p>
                <button
                  className="primary"
                  disabled={busy}
                  onClick={() =>
                    void run(async () =>
                      setLink(await invoke<string>("pairing_link")),
                    )
                  }
                >
                  Gerar link de pareamento
                </button>
                {link && (
                  <div className="copy-link">
                    <label>
                      Link temporário
                      <input
                        ref={linkField}
                        value={link}
                        readOnly
                        onFocus={(event) => event.target.select()}
                      />
                    </label>
                    <button
                      className="secondary"
                      onClick={async () => {
                        try {
                          if (navigator.clipboard) {
                            await navigator.clipboard.writeText(link);
                            setMessage("Link copiado.");
                            return;
                          }
                        } catch {
                          // Some WebView or OS policies require manual copying.
                        }
                        linkField.current?.focus();
                        linkField.current?.select();
                        setMessage("Pressione Ctrl+C para copiar.");
                      }}
                    >
                      Copiar link
                    </button>
                  </div>
                )}
                <button
                  className="text-button"
                  disabled={busy}
                  onClick={() =>
                    void run(async () => {
                      await invoke("revoke_devices");
                      setLink("");
                      setMessage("Acessos revogados.");
                    })
                  }
                >
                  Revogar acessos
                </button>
              </>
            ) : (
              <>
                <p>
                  Ative o compartilhamento nas configurações para gerar o link.
                </p>
                {!settings && (
                  <a className="secondary" href="#configuracoes">
                    Abrir configurações
                  </a>
                )}
              </>
            )}
          </section>
        </div>
      </main>
    </div>
  );
}
