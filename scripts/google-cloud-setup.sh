#!/bin/sh
# Walks through docs/google-cloud-setup.md on the Mac or Linux: opens each Google Cloud page in the browser, waits
# while you do that step, then imports the downloaded Desktop client into Gallery Syncher.
# Google has no API for an External consent screen or a Desktop OAuth client, so those steps stay in the browser.
# With the gcloud CLI installed and signed in, steps 1 and 2 (project and APIs) are done for you.
#
# Usage: sh scripts/google-cloud-setup.sh [project-id]
#   GALLERY_SYNCHER=/path/to/gallery-syncher   the command-line app (default: gallery-syncher on PATH, or the Mac app's)
set -eu

project=${1:-gallery-syncher-$(date +%s | tail -c 7)}
gs=${GALLERY_SYNCHER:-}
if [ -z "$gs" ]; then
  if command -v gallery-syncher >/dev/null 2>&1; then gs=gallery-syncher
  elif [ -x "/Applications/Gallery Syncher.app/Contents/MacOS/gallery-syncher" ]; then gs="/Applications/Gallery Syncher.app/Contents/MacOS/gallery-syncher"
  else gs=""; fi
fi

open_url() {
  echo "  $1"
  if command -v open >/dev/null 2>&1; then open "$1"; elif command -v xdg-open >/dev/null 2>&1; then xdg-open "$1" >/dev/null 2>&1 & fi
}
step() { # title, url, what to do
  printf '\n== %s ==\n' "$1"
  open_url "$2"
  printf '%s\n' "$3"
  printf 'Press Return when done. '
  read -r _
}

echo "This sets up your own Google sign-in for Gallery Syncher (docs/google-cloud-setup.md)."
echo "Your Google account needs 2-Step Verification on (myaccount.google.com > Security)."
q="?project=$project"

if command -v gcloud >/dev/null 2>&1 && gcloud auth list --filter=status:ACTIVE --format='value(account)' 2>/dev/null | grep -q .; then
  echo; echo "== 1-2. Project $project and its APIs (gcloud) =="
  gcloud projects describe "$project" >/dev/null 2>&1 || gcloud projects create "$project" --name="Gallery Syncher"
  gcloud services enable photoslibrary.googleapis.com drive.googleapis.com --project "$project"
else
  step "1. Create a project" "https://console.cloud.google.com/projectcreate" \
    "Name it Gallery Syncher, keep \"No organization\", click Create. Note the project ID under the name."
  printf 'Project ID shown on the page: '
  read -r project
  q="?project=$project"
  step "2a. Turn on the Photos Library API" "https://console.cloud.google.com/apis/library/photoslibrary.googleapis.com$q" "Click Enable."
  step "2b. Turn on the Google Drive API" "https://console.cloud.google.com/apis/library/drive.googleapis.com$q" "Click Enable."
fi

step "3. Consent screen" "https://console.cloud.google.com/auth/overview/create$q" \
  "App name Gallery Syncher, your address for support and contact, Audience External; tick the User Data Policy, Continue, Create."
echo "The four scopes to paste in the next step:"
echo "  https://www.googleapis.com/auth/photoslibrary.appendonly,https://www.googleapis.com/auth/photoslibrary.readonly.appcreateddata,https://www.googleapis.com/auth/drive.readonly,https://www.googleapis.com/auth/drive.file"
step "4. Scopes" "https://console.cloud.google.com/auth/scopes$q" \
  "Add or remove scopes > Manually add scopes: paste them, Add to table, Update, then Save."
step "5. Test user" "https://console.cloud.google.com/auth/audience$q" \
  "Test users > Add users: your own Google address, Return, Save."
step "6. Desktop client" "https://console.cloud.google.com/auth/clients/create$q" \
  "Application type Desktop app, name Gallery Syncher, Create, then Download JSON."

dl="$HOME/Downloads"
file=$(ls -t "$dl"/*.json 2>/dev/null | while read -r f; do grep -q '"installed"' "$f" && grep -q 'googleusercontent' "$f" && { echo "$f"; break; }; done || true)
printf '\n== 7. Import ==\n'
if [ -z "$file" ]; then
  printf 'Path of the downloaded client JSON: '
  read -r file
else
  echo "Found $file"
fi
if [ -z "$gs" ]; then
  echo "Gallery Syncher's command line wasn't found. Import later with: gallery-syncher google-client \"$file\""
  exit 0
fi
"$gs" google-client "$file"
echo "Done."
