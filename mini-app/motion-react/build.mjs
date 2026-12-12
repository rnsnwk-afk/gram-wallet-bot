import { build } from "esbuild";
import { mkdir } from "node:fs/promises";
import { spawnSync } from "node:child_process";

const outdir = "../dist/motion/bundles";
await mkdir(outdir, { recursive: true });
await build({
  entryPoints: { preview: "src/preview.tsx" },
  outdir,
  bundle: true,
  splitting: true,
  format: "esm",
  minify: true,
  jsx: "automatic",
  legalComments: "linked",
  alias: {
    "@/lib/utils": "./src/lib/utils.ts",
    "@/components/ui/button": "./src/components/ui/button.tsx",
    "@/components/ui/card": "./src/components/ui/card.tsx",
  },
});
const css = spawnSync(process.execPath, ["node_modules/@tailwindcss/cli/dist/index.mjs", "-i", "src/tailwind.css", "-o", outdir + "/preview.css", "--minify"], { stdio: "inherit" });
if (css.error) throw css.error;
if (css.status !== 0) process.exitCode = css.status || 1;
