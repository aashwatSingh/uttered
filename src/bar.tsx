import { createRoot } from "react-dom/client";
import { Bar } from "./bar/Bar";
import "./styles/tokens.css";
import "./styles/bar.css";

createRoot(document.getElementById("bar")!).render(<Bar />);
