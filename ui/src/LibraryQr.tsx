import { invoke } from "@tauri-apps/api/core";
import { useEffect, useRef, useState } from "react";

type QrMatrix = {
  origin: string;
  width: number;
  modules: number[];
};

const border = 4;
const scale = 6;

export function LibraryQr({ origin }: { origin: string }) {
  const [matrix, setMatrix] = useState<QrMatrix>();
  const [failed, setFailed] = useState(false);
  const canvas = useRef<HTMLCanvasElement>(null);

  useEffect(() => {
    let current = true;
    void invoke<QrMatrix | null>("library_qr")
      .then((result) => {
        if (!current) return;
        if (result?.origin === origin) setMatrix(result);
        else setFailed(true);
      })
      .catch(() => {
        if (current) setFailed(true);
      });
    return () => {
      current = false;
    };
  }, [origin]);

  useEffect(() => {
    const element = canvas.current;
    const context = element?.getContext("2d");
    if (!matrix || !element || !context) return;
    context.fillStyle = "#fff";
    context.fillRect(0, 0, element.width, element.height);
    context.fillStyle = "#000";
    matrix.modules.forEach((dark, index) => {
      if (!dark) return;
      const x = index % matrix.width;
      const y = Math.floor(index / matrix.width);
      context.fillRect(
        (x + border) * scale,
        (y + border) * scale,
        scale,
        scale,
      );
    });
  }, [matrix]);

  if (failed) return <p>QR Code indisponível. Use Copiar endereço.</p>;
  if (!matrix) return <p role="status">Gerando QR Code…</p>;

  const size = (matrix.width + 2 * border) * scale;
  return (
    <figure className="library-qr">
      <canvas
        ref={canvas}
        width={size}
        height={size}
        role="img"
        aria-label="QR Code para abrir a biblioteca"
      />
      <figcaption>Escaneie com a câmera do outro aparelho.</figcaption>
    </figure>
  );
}
