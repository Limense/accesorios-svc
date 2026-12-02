# Builds static/app.css with the Tailwind v4 standalone CLI.
# Usage:  .\scripts\css.ps1          (one build)
#         .\scripts\css.ps1 -Watch   (rebuild on every change while you edit)
param([switch]$Watch)
$ErrorActionPreference = "Stop"
if (-not (Test-Path .\tailwindcss.exe)) {
    Write-Error "tailwindcss.exe not found in the repo root. Download tailwindcss-windows-x64.exe v4.3.5 (the version CI uses) from https://github.com/tailwindlabs/tailwindcss/releases/tag/v4.3.5 and rename it to tailwindcss.exe."
}
if ($Watch) { .\tailwindcss.exe -i assets/input.css -o static/app.css --watch }
else        { .\tailwindcss.exe -i assets/input.css -o static/app.css --minify }
