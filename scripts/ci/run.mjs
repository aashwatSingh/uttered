// Runs a command for CI. If it fails, the useful part of its output is written as
// GitHub error annotations and into the step summary, both readable through the API
// without access to the raw logs.
// Usage: node scripts/ci/run.mjs "<label>" <command> [args...]
import { spawn } from "node:child_process";
import { appendFileSync } from "node:fs";

const [label, ...command] = process.argv.slice(2);
if (!label || command.length === 0) {
  console.error('usage: run.mjs "<label>" <command> [args...]');
  process.exit(2);
}

const quote = (a) => (/^[\w@%+=:,./\\-]+$/.test(a) ? a : `"${a.replace(/"/g, '\\"')}"`);
const child = spawn(command.map(quote).join(" "), {
  shell: true,
  env: { ...process.env, CARGO_TERM_COLOR: "never", FORCE_COLOR: "0", NO_COLOR: "1" },
});

let output = "";
const collect = (stream) => (data) => {
  stream.write(data);
  output += data.toString();
  if (output.length > 4_000_000) output = output.slice(-3_000_000);
};
child.stdout.on("data", collect(process.stdout));
child.stderr.on("data", collect(process.stderr));

child.on("error", (error) => finish(1, String(error)));
child.on("close", (code, signal) => finish(code ?? 1, signal ? `killed by ${signal}` : ""));

// Keeps compiler error blocks and test failures, then the end of the output.
function digest(text) {
  const lines = text.replace(/\x1b\[[0-9;]*m/g, "").split(/\r?\n/);
  const picked = [];
  let inBlock = false;
  for (const line of lines) {
    if (/^(error(\[E\d+\])?:|error TS\d+|---- .+ stdout ----|thread '.*' panicked|failures:)|: error(\s|:)|error LNK\d+|fatal error|\bFAIL\b|✗|×/.test(line)) inBlock = true;
    else if (inBlock && (line.trim() === "" || /^\s*(Compiling|Checking|Running|warning:)/.test(line))) {
      inBlock = false;
      picked.push("");
    }
    if (inBlock) picked.push(line);
  }
  const tail = lines.slice(-40).join("\n");
  const errors = picked.join("\n").slice(0, 45_000);
  return errors ? `${errors}\n--- end of output ---\n${tail}` : lines.slice(-120).join("\n");
}

function finish(code, note) {
  if (code !== 0) {
    const body = [note, digest(output)].filter(Boolean).join("\n").slice(0, 56_000);
    const escape = (s) => s.replace(/%/g, "%25").replace(/\r/g, "%0D").replace(/\n/g, "%0A");
    const size = 14_000;
    for (let i = 0; i * size < body.length; i++) {
      const title = `${label} failed on ${process.env.RUNNER_OS ?? process.platform} (part ${i + 1})`;
      process.stdout.write(`\n::error title=${title}::${escape(body.slice(i * size, (i + 1) * size))}\n`);
    }
    if (process.env.GITHUB_STEP_SUMMARY) {
      appendFileSync(process.env.GITHUB_STEP_SUMMARY, `### ${label} failed\n\n\`\`\`\`\n${body}\n\`\`\`\`\n`);
    }
  }
  process.exit(code);
}
