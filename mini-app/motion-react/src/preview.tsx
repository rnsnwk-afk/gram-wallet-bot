import { useState, type ComponentType } from "react";
import { createRoot } from "react-dom/client";
import { MotionConfig } from "motion/react";
import type { AIState } from "./vendor/ai-core";
import type { AITask } from "./vendor/ai-task-list";

const params = new URLSearchParams(location.search);
const componentId = params.get("component") ?? "";
const theme = params.get("theme") === "light" ? "light" : "dark";
document.documentElement.classList.toggle("dark", theme === "dark");
document.documentElement.dataset.theme = theme;

function TaskPreview({ Component }: { Component: ComponentType<any> }) {
  const labels = ["Read wallet balances", "Check supported networks", "Prepare a quote"];
  const [step, setStep] = useState(0);
  const tasks: AITask[] = labels.map((label, index) => ({
    id: String(index), label,
    status: index < step ? "done" : index === step ? "running" : "pending",
  }));
  return <div className="preview-stack">
    <Component label="Quote checklist" tasks={tasks} />
    <button className="preview-control" type="button" onClick={() => setStep((step + 1) % 4)}>
      {step === 3 ? "Reset checklist" : "Complete step"}
    </button>
  </div>;
}

function OrbPreview({ Component }: { Component: ComponentType<any> }) {
  const [state, setState] = useState<AIState>("idle");
  return <div className="preview-stack">
    <Component state={state} />
    <label>Orb state <select className="preview-control" value={state} onChange={e => setState(e.target.value as AIState)}>
      {["idle", "listening", "thinking", "streaming", "done", "error"].map(value => <option key={value}>{value}</option>)}
    </select></label>
  </div>;
}

async function start() {
  const anchor = document.getElementById("preview");
  if (!anchor) return;
  if (!/^[a-z][a-z0-9-]+$/.test(componentId) || componentId === "ai-core") {
    anchor.textContent = "Preview not found";
    return;
  }
  try {
    const { default: Component } = await import(`./vendor/${componentId}.tsx`);
    const customized: Record<string, object> = {
      "db-command-button": {placeholder: "Find an asset", onSearch: (value: string) => {
        const output = document.getElementById("preview-output");
        if (output) output.textContent = "Search: " + value;
      }},
      "detent-dial": {label: "Amount"},
      "card-field": {testMode: true},
      "ai-voice": {demo: false},
      "morph-popover": {label: "Wallet note", placeholder: "Add a note", sentLabel: "Saved in preview"},
      "scrubber": {label: "Amount"},
      "music-toggle": {title: "Astral signal", artist: "Motion preview", src: "/motion/assets/astral-signal.wav"},
    };
    createRoot(anchor).render(<MotionConfig reducedMotion="user">
      {componentId === "ai-task-list" ? <TaskPreview Component={Component} />
        : componentId === "siri-orb" ? <OrbPreview Component={Component} />
        : <Component {...customized[componentId]} />}
    </MotionConfig>);
  } catch (error) {
    console.error(error);
    anchor.textContent = "Unable to load preview";
  }
}
void start();
