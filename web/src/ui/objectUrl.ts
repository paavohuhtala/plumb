// Images the daemon sends as bytes, since an <img> can't carry the session token: an object URL for them, made and
// revoked in one effect, so a URL is never revoked while the component still shows it.
import { useEffect, useState } from "react";

export function useObjectUrl(bytes: ArrayBuffer | null | undefined, type = "image/png"): string | undefined {
  const [url, setUrl] = useState<string>();
  useEffect(() => {
    if (!bytes) return undefined;
    const made = URL.createObjectURL(new Blob([bytes], { type }));
    // The URL is an external resource with a lifetime to manage, which is what an effect is for.
    // oxlint-disable-next-line react/set-state-in-effect
    setUrl(made);
    return () => {
      URL.revokeObjectURL(made);
      setUrl(undefined);
    };
  }, [bytes, type]);
  return url;
}
