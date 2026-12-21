# ui5-bestpractice-lint guide

Check SAPUI5 and OpenUI5 projects for 58 best practices across JavaScript, TypeScript, XML views and fragments, manifests, resource bundles, HTML and CSS. The Rust engine runs locally as WebAssembly. The Node.js command reads the files and prints findings without modifying or executing your app.

## Running the CLI

Install with `npm install -D ui5-bestpractice-lint` using Node.js 20 or later. You can pass multiple files or directories. The default is the current directory.

After installation, `npx uilint` is shorthand for `npx ui5-bestpractice-lint`. Both commands use the same options and configuration.

Run `npx uilint main.controller.js` to check a single file or `npx uilint controller` to check a folder and its subfolders. If a name is missing from the current directory, the CLI searches below it for the exact filename or, for an extensionless name, the folder. Use the same capitalization as the file or folder.

If multiple paths match, the CLI lists them and exits with code 2. Rerun with a path such as `npx uilint app/shop/webapp/controller/main.controller.js`. Explicit paths always select that location. For a folder whose name contains a dot, pass its path.

```sh
npx ui5-bestpractice-lint app/*/webapp
npx ui5-bestpractice-lint webapp/controller webapp/view
npx ui5-bestpractice-lint --strict webapp
npx ui5-bestpractice-lint --format json webapp > ui5-findings.json
```

Text output groups findings by file. Each row shows the line and column, status, rule and description. Terminals show `(error)` in red and `(warning)` in yellow.

In the [VS Code terminal](https://code.visualstudio.com/docs/terminal/basics#_links), **Cmd+click** a location such as `1:23` on macOS (**Ctrl+click** on Windows or Linux) to open the file at that line and column. The terminal must support OSC 8 hyperlinks and the [VS Code URL handler](https://code.visualstudio.com/docs/configure/command-line#_opening-vs-code-with-urls). If the terminal displays plain text, use VS Code’s integrated terminal and rerun the command.

Redirected output is plain by default. Set `NO_COLOR=1` to disable colors or `FORCE_COLOR=1` to enable them in a pipe. Use `FORCE_HYPERLINK=0` to disable links or `FORCE_HYPERLINK=1` to include them when piping text. Link targets include the absolute local file path. JSON always stays plain.

For example, `<Button xmlns="sap.m" text="Save" press="onSave"/>` produces these warnings.

```text
Save.fragment.xml

        1:1 (warning) stable-id  Give Button a stable local ID for testing and adaptation.
        1:23 (warning) i18n-text  Move Button.text into a resource bundle and bind it through i18n.
        1:35 (warning) controller-handler  Use .onSave to resolve this handler on the controller.
```

Set a local ID, add `save=Save` to the i18n resource bundle, and use the controller-relative name of the existing handler.

```xml
<Button xmlns="sap.m" id="save" text="{i18n>save}" press=".onSave"/>
```

## CI

Add `"lint:ui5": "ui5-bestpractice-lint --strict webapp"` to the `scripts` object of your app's `package.json`. Run `npm run lint:ui5` in CI.

| Exit | Meaning |
| --- | --- |
| 0 | Checks passed. Warnings are allowed by default. |
| 1 | At least one error, or a warning with `--strict`. |
| 2 | Invalid options, unsupported input, no matching files, or a read or execution failure. Details go to stderr. |

`--format json` prints an object with `filesChecked`, `errors`, `warnings` and a `findings` array. Each finding includes `file`, `line`, `column`, `severity`, `rule` and `message`. Paths are relative to the working directory. Locations start at 1. Files and findings are sorted for repeatable output.

## Project policy

Run the linter on complete `webapp` folders for cross-file checks. Each scanned manifest directory or `webapp` forms its own app, so one app's translations and services cannot satisfy checks in another. Only the files you pass are read. A partial scan can miss project context.

All settings are optional. These are the defaults for `.ui5-bestpractice-lint.json` in the directory where you run the command. Use `--config team.json` to supply another file.

```json
{
  "approvedLibraries": [],
  "forbiddenNamespaces": [],
  "cssPrefixes": [],
  "globals": [],
  "maxFunctionLines": 80,
  "hungarianNotation": true
}
```

- `approvedLibraries` lists reviewed module names, library IDs or script paths. An entry such as `lodash` covers `lodash/fp`. An empty list leaves detected external libraries subject to review. This check cannot establish license compliance or official approval.
- `forbiddenNamespaces` adds dotted namespaces and their descendants to the built-in list. For example, `corp.legacy` also matches `corp/legacy/Button`.
- `cssPrefixes` sets literal class prefixes without the dot, such as `["kb-", "chatApp"]`. By default a dash, underscore or internal capital in an application class is a signal of namespacing.
- `globals` adds known global identifiers to the browser, JS and UI5 defaults. A file can also declare `/* global External */`.
- `maxFunctionLines` must be positive. `hungarianNotation` enables an advisory warning. Set it to `false` to omit this recommendation, including from strict CI.

## Checklist coverage

The checks below emit warnings except for `undeclared-variable`, which is an error. Review a warning in context before changing application code. The thresholds and naming conventions are team defaults.

### Code quality and maintainability

| Rule | What it checks |
| --- | --- |
| `undeclared-variable` | Unresolved value references, with exceptions for known globals and direct `typeof` probes. |
| `global-variable` | Script-scope declarations and writes to application properties on `window` or `globalThis`. Prefer module-local state. |
| `unused-binding` | Unread variables, functions, imports and parameters. Prefix intentional placeholders with `_`. |
| `unreachable-code` | Statements immediately following unconditional return, throw, break or continue. |
| `private-member` | Access to another object's underscore-prefixed member. Access through `this` is allowed. |
| `no-console-log` | Global `console.log` calls. Use `sap/base/Log` for intentional diagnostics. |
| `native-browser-api` | Global window access, native browser dialogs and direct XMLHttpRequest construction. |
| `prefer-constant` | Hardcoded comparison and switch values, timer delays and repeated uppercase strings. Extract meaningful constants. |
| `write-in-loop` | Modify, update, delete and similar calls within loops and common iterator callbacks. Review for batching. |
| `lifecycle-order` | Declaration order of `onInit`, `onBeforeRendering`, `onAfterRendering`, `onExit`. This is a readability convention. Actual event timing requires runtime testing. |
| `modularize` | Long functions, excluding UI5 module factory wrappers. |
| `duplicate-code` | Identical function bodies with at least three statements in the same app. |
| `redundant-comment` | Line comments repeating the adjacent statement or its opening words. |
| `formatting` | Trailing whitespace, mixed tab/space indentation and tight variable initializers. This spot check cannot establish whether Beautify ran. |
| `file-location` | Under `webapp`, checks `controller/`, `view/`, `fragment/` (also `fragments/` or `view/`), `css/`, `i18n/` and root entry files. |
| `hungarian-notation` | Suggests `s`, `b`, `i`, `f`, `a`, `o` or `m`, and `r` for obvious literal types in variables, class fields, `this` assignments and selected object fields. Uppercase constants are exempt. |

### Text, dependencies and application structure

| Rule | What it checks |
| --- | --- |
| `i18n-text` | Extends the XML check to common JS control settings, setters, MessageBox/MessageToast calls and manifest text. Use resource keys and placeholders for visible strings. |
| `missing-i18n-key` | Checks simple `{i18n>key}` bindings, literal `getText("key")` and manifest `{{key}}` references against the base `i18n.properties` when a manifest or base bundle is scanned. Custom bundle names, escaped keys and locale completeness need separate review. |
| `restricted-namespace` | Checks module paths, SAP global references, XML namespaces and manifest libraries for `sap.ui.commons`, `sap.ui.ux3`, `sap.ca`, `sap.me`, `sap.makit` and configured additions. |
| `library-approval` | Flags unlisted external candidates in bare imports, third-party or vendor paths, external scripts and non-SAP manifest libraries. Does not audit transitive dependencies. |
| `ui5-jquery` | Detects separately loaded jQuery. Prefer `sap/ui/thirdparty/jquery` supplied by the app's UI5 version. Does not compare version numbers. |
| `initial-dependencies` | Eager table, value-help and dialog dependencies that could load on first use. |
| `minimal-index` | Inline JavaScript or more than 12 start tags from the body onward in `index.html`. |
| `mvc-separation` | UI dependencies and view operations in model modules, data operations in JS views and direct network calls in controllers. |
| `no-core-model` | `setModel` on `sap.ui.getCore()` directly or via a simple variable. Prefer component or view scope. |
| `one-odata-model` | Repeated service URLs or data source names across manifest models and literal ODataModel constructors. Trailing slashes and query strings are ignored. |
| `hardcoded-url` | Literal web URLs and selected request or service paths in app code. Move service configuration into the descriptor. |
| `url-manipulation` | Common URL concatenation, request interpolation and direct location changes. |
| `use-routing` | Direct navigation and multiple XML views without manifest routes. Review external links separately. |

See SAP's [deprecated libraries](https://help.sap.com/docs/SAPUI5/27c345764bb244f982d5a079f556e564/a87ca843bcee469f82a9072927a7dcdb.html), [bundled jQuery guidance](https://help.sap.com/docs/ABAP_PLATFORM_NEW/468a97775123488ab3345a0c48cadd8f/147eef96aa5f4126ac99f10e25bac75e.html) and [controller lifecycle](https://help.sap.com/docs/UI_ADD-ON_FOR_SAP_NETWEAVER_20/b4b7cba328bc480d9b373c7da9335537/121b8e6337d147af9819129e428f1f75.html).

### Fragments, interaction, layout and styling

| Rule | What it checks |
| --- | --- |
| `xml-fragment` | Non-XML fragment files, legacy factories and explicit non-XML types. |
| `lazy-fragment` | Direct fragment loads during `onInit`. Load on demand and cache the result. |
| `dialog-fragment` | Dialogs and popovers declared in XML views or constructed in scripts. Consider a reusable XML fragment. |
| `responsive-layout` | Common XML containers wider than 360 fixed pixels, disabled device types or an application library list missing `sap.m`. |
| `device-model` | A scanned Component.js or Component.ts without a detected model named `device` in the manifest or a `setModel` call. |
| `action-feedback` | Non-lifecycle `onX` handlers with an await or common data request and no recognized feedback or progress. |
| `busy-indicator` | Such handlers with messaging alone. Recognizes progress controls, busy indicators, `setBusy(true)` and common model busy states. |
| `dom-events` | Direct browser event registration, common jQuery handlers and inline HTML events. |
| `dom-manipulation` | Direct document node changes, content assignments and selected jQuery mutations. Use UI5 APIs. |
| `css-control-class` | Selectors overriding framework classes such as `.sapMBtnInner`. |
| `css-dom-element` | Selectors targeting DOM type names such as `button`. |
| `css-generated-id` | IDs starting with `__` or `application-`, or containing `--`. |
| `css-namespace` | Each selector in a group must include an application class matching the prefix policy. |

These checks identify candidates for review. Confirm Fiori usability, device behavior, fragment reuse, feedback timing and delegated work in the running app. See [SAP's CSS guidance](https://help.sap.com/docs/SAP_NETWEAVER_AS_ABAP_752/468a97775123488ab3345a0c48cadd8f/9d87f925dfbb4e99b9e2963693aa00ef.html).

## Core rules

The severities are project defaults. The linter also reports a `syntax` error for invalid JS/TS, XML or manifest JSON and continues checking other files.

### JavaScript and TypeScript

| Rule | Level | Check |
| --- | --- | --- |
| `no-sync-require` | Error | Replace `sap.ui.requireSync`, `jQuery.sap.require` or `$.sap.require` with declared dependencies or asynchronous loading. |
| `single-define` | Error | Split multiple `sap.ui.define` calls into separate files. |
| `top-level-define` | Error | Define the module at the top level, outside conditionals and callbacks. |
| `anonymous-define` | Warning | Omit the explicit module name so the loader can derive it. |
| `no-jquery-sap` | Warning | Replace other global `jQuery.sap.*` and `$.sap.*` calls with UI5 modules. |
| `no-get-core` | Warning | Migrate away from `sap.ui.getCore()`. Use `this.byId()` for a controller's own view controls. |
| `no-global-constructor` | Warning | Import the constructor before creating a control such as `new sap.m.Button()`. |
| `no-global-call` | Warning | Import the module before calling methods such as `sap.m.MessageToast.show()`. |
| `no-legacy-factory` | Warning | Migrate legacy global view, fragment, component and controller factories. |

The [SAP module loading guidance](https://help.sap.com/docs/ABAP_PLATFORM_NEW/468a97775123488ab3345a0c48cadd8f/00737d6c1b864dc3ab72ef56611491c4.html), [developer best practices](https://help.sap.com/docs/SAPUI5/b2f662dd9d7a4ec680056733050b4d34/28fcd55b04654977b63dacbee0552712.html?version=1.143) and [performance guide](https://github.com/SAP-docs/sapui5/blob/main/docs/05_Developing_Apps/performance-speed-up-your-app-408b40e.md) explain the migration patterns.

### XML views and fragments

| Rule | Level | Check |
| --- | --- | --- |
| `unique-id` | Error | Use distinct literal control IDs within a file. |
| `stable-id` | Warning | Assign a stable ID to static controls. Common bound aggregation templates are exempt. |
| `i18n-text` | Warning | Move literal labels, titles, tooltips and similar user-facing text to a resource bundle. |
| `controller-handler` | Warning | Prefix bare controller handlers on common events with a dot, for example `press=".onSave"`. |

See SAP's guidance on [stable IDs](https://help.sap.com/docs/ABAP_PLATFORM_NEW/468a97775123488ab3345a0c48cadd8f/79e910e6a0d949c7acb051b33170bebc.html), [translatable text](https://help.sap.com/docs/SAPUI5/3f47ec0c79a547aeaa23090b74c9520c/df86bfbeab0645e5b764ffa488ed57dc.html) and [XML event handling](https://help.sap.com/docs/ABAP_PLATFORM_NEW/468a97775123488ab3345a0c48cadd8f/b0fb4de7364f4bcbb053a99aa645affe.html).

### manifest.json

| Rule | Level | Check |
| --- | --- | --- |
| `app-id` | Error | Supply a nonempty `sap.app/id`. |
| `min-ui5-version` | Warning | Declare a nonempty `sap.ui5/dependencies/minUI5Version` string or array of strings. |
| `async-loading` | V1 warning, V2 error | Use `true` for explicit V1 root view and routing config async flags. Remove both flags in V2. |
| `no-manifest-js` | V1 warning, V2 error | Load JavaScript via module dependencies. Remove `sap.ui5/resources/js` entirely in V2. |

The manifest rules use [SAP's asynchronous loading guidance](https://help.sap.com/docs/ABAP_PLATFORM_NEW/468a97775123488ab3345a0c48cadd8f/676b636446c94eada183b1218a824717.html) and [Manifest V2 changes](https://help.sap.com/docs/ABAP_PLATFORM_NEW/468a97775123488ab3345a0c48cadd8f/be0cf40f61184b358b5faedaec98b2da.html). The root `_version` determines V2 behavior. The linter leaves absent V1 async flags alone because a component can enable async creation in code.

## Scope

- Directory scans include `.js`, `.ts`, their CommonJS, ES module and JSX variants, `.view.xml`, `.fragment.xml`, `manifest.json`, `index.html`, CSS, `i18n.properties`, localized `i18n_*.properties` and legacy HTML/JSON fragments. Pass UTF-8 files.
- Directory scans skip hidden entries, symlinks, dependencies, build and test output, UI5 resource directories, declaration files, `*.min.js` and `*-preload.js`. Explicit file arguments can check generated files.
- Oxc parses scripts and resolves local bindings. Checks use static global paths and recognize some ES default and positional UI5 imports. Dynamic aliases, type checking and full UI5 API version checks are outside this release.
- XML checks target capitalized control tags in `sap.m`, `sap.f`, `sap.tnt`, `sap.uxap`, `sap.ui.table`, `sap.ui.layout`, `sap.ui.layout.form`, `sap.ui.unified` and `sap.ui.comp.valuehelpdialog`. Template and text detection use common patterns. Review warnings for application-specific exceptions.
- Manifest checks apply when `sap.app` or `sap.ui5` is present. Only selected fields are validated. CSS and HTML are tokenized for policy checks without full syntax validation.

## Build from the source workspace

The following steps are for contributors with a source checkout. The npm package includes the compiled engine.

Install stable Rust 1.98 or newer with rustup. The binding generator version must match the pinned Rust crate. Rust is only needed for development.

```sh
rustup target add wasm32-unknown-unknown
cargo install wasm-bindgen-cli --version 0.2.130 --locked --bin wasm-bindgen
npm ci
npx playwright install
npm test
npm pack
```

`npm run build` compiles the Rust library and generates the Node.js bindings under `pkg/`. Both `npm test` and `npm pack` rebuild first. Playwright tests cover the rules, CLI behavior and an offline install. The terminal output captures are in `test-screenshots/`. Open the report with `npx playwright show-report`.

To add a rule, edit the relevant module in `src/`, add passing and failing examples to `tests/cli.spec.js` or `tests/checklist.spec.js`, and update the rule table. Refresh `THIRD_PARTY_NOTICES.txt` when changing Rust dependencies.
