# `ui5-bestpractice-lint`

A command-line linter for SAPUI5 and OpenUI5 apps. It runs 58 checks locally, including missing translations, duplicate control IDs, and synchronous module loading.

## Usage

Requires Node.js 20 or later. The Rust engine ships as WebAssembly.

```sh
npm install -D ui5-bestpractice-lint
npx ui5-bestpractice-lint webapp
```

After installation, use `npx uilint` as a shortcut. The npm package named `uilint` is a different tool.

- `npx uilint main.controller.js` finds and checks one file.
- `npx uilint controller` finds a folder and checks its contents.
- `npx uilint app/*/webapp` checks multiple CAP apps.

Local paths take priority. If a name matches several paths, choose one from the list and rerun the command with that path.

## Example

This button uses a hardcoded label.

```xml
<Button xmlns="sap.m" id="save" text="Save" />
```

```text
webapp/view/Main.view.xml

        1:33 (warning) i18n-text  Move Button.text into a resource bundle and bind it through i18n.
```

Add `save=Save` to `webapp/i18n/i18n.properties` and bind the label with `text="{i18n>save}"`.

In the VS Code terminal, **Cmd+click** (macOS) or **Ctrl+click** (Windows/Linux) `1:33` to open the file at that location.

## Documentation

- `--strict` fails on warnings as well as errors.
- `--format json` prints a machine-readable report.
- `--config team.json` loads project settings.

Run `npx ui5-bestpractice-lint --help` for usage or see `node_modules/ui5-bestpractice-lint/GUIDE.md` for all rules and settings.
