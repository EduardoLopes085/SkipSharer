import { invoke } from "@tauri-apps/api/core";
import { useState } from "react";

const listenerMessages = {
  stopped:
    "O servidor LAN está parado. Inicie o compartilhamento para testar a porta.",
  reconnecting: "O servidor está tentando reconectar à rede local.",
  reachable_from_pc: "A porta do servidor respondeu neste PC.",
  unreachable_from_pc: "A porta do servidor não respondeu neste PC.",
};

type Diagnosis = {
  listener: keyof typeof listenerMessages;
  origin: string | null;
  configured_port: number;
  active_port: number | null;
  certificate: "http" | "invalid" | "no_address" | "matches" | "does_not_match";
  checked_ip: string | null;
  suggested_ip: string | null;
};

function certificateMessage({ certificate, checked_ip }: Diagnosis) {
  switch (certificate) {
    case "http":
      return "A configuração atual usa HTTP.";
    case "invalid":
      return "O certificado salvo está ilegível. Importe o certificado e a chave novamente.";
    case "no_address":
      return "Conecte o PC a uma rede privada para verificar o IP do certificado.";
    case "matches":
      return `O certificado HTTPS inclui o IP ${checked_ip}.`;
    case "does_not_match":
      return `O certificado HTTPS não inclui o IP ${checked_ip}. Escolha um IP coberto ou importe outro certificado.`;
  }
}

export function ConnectionDiagnostics({ ready }: { ready: boolean }) {
  const [report, setReport] = useState<Diagnosis>();
  const [testing, setTesting] = useState(false);
  const [error, setError] = useState("");

  async function diagnose() {
    setTesting(true);
    setError("");
    setReport(undefined);
    try {
      setReport(await invoke<Diagnosis>("diagnose_connection"));
    } catch (error) {
      setError(
        typeof error === "string"
          ? error
          : "Não foi possível testar a conexão.",
      );
    } finally {
      setTesting(false);
    }
  }

  return (
    <details className="pair-alternative">
      <summary>Problemas para conectar?</summary>
      <div className="connection-diagnostic">
        <p>
          Conecte os aparelhos à mesma rede. No Firewall do Windows, permita o
          SkipSharer nas redes privadas.
        </p>
        <button
          type="button"
          className="secondary"
          disabled={!ready || testing}
          onClick={() => void diagnose()}
        >
          {testing ? "Testando…" : "Testar conexão no PC"}
        </button>
        {error && <p role="alert">{error}</p>}
        {report && (
          <div role="status" className="diagnostic-result">
            <p>
              <strong>{listenerMessages[report.listener]}</strong>
            </p>
            {report.origin && <p className="address">{report.origin}</p>}
            {report.active_port !== null &&
              report.active_port !== report.configured_port && (
                <p>
                  A porta configurada é {report.configured_port}. Use a porta
                  ativa {report.active_port}.
                </p>
              )}
            {report.suggested_ip &&
              report.checked_ip !== report.suggested_ip && (
                <p>O Windows sugere usar o IP {report.suggested_ip}.</p>
              )}
            <p>{certificateMessage(report)}</p>
            <p>
              Abra o endereço no outro aparelho para testar o acesso pelo Wi-Fi
              e, em HTTPS, a confiança no certificado.
            </p>
          </div>
        )}
      </div>
    </details>
  );
}
