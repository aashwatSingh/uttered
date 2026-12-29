import { useEffect, useState } from "react";

/** Browser only: stands in for the floating window that the real app puts on the desktop. */
export default function BarPreview() {
  const [size, setSize] = useState({ width: 80, height: 24 });
  const [top, setTop] = useState(false);
  useEffect(() => {
    const mock = window.__utteredMock;
    if (!mock) return;
    mock.onBarSize = (width, height) => setSize({ width, height });
    void mock.getSettings().then((s) => setTop(s.bar.position === "top"));
    return mock.on("settingsChanged", (s) => setTop(s.bar.position === "top"));
  }, []);
  return <iframe className="bar-preview" data-top={top || undefined} title="Floating bar" src="/bar.html" style={{ width: size.width, height: size.height }} />;
}
