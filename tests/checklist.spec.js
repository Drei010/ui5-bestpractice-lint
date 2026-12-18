const { test, expect } = require('@playwright/test');
const { project } = require('./project');

function rules(result) {
  return result.findings.map(f => f.rule);
}

const manifest = (ui5 = {}, app = {}) => JSON.stringify({
  'sap.app': { id: 'demo.sales', ...app },
  'sap.ui5': { dependencies: { minUI5Version: '1.136.0' }, ...ui5 },
});

test('resolves static i18n keys inside each app, including JS imports and manifest titles', ({}, info) => {
  const app = project(info, {
    'a/webapp/manifest.json': manifest({}, { title: '{{title}}' }),
    'a/webapp/i18n/i18n.properties': '# save=x\ntitle = Titel\nshared: Hi',
    'a/webapp/view/App.view.xml': '<Button xmlns="sap.m" id="save" text="{i18n>save}" tooltip="{i18n>shared}"/>',
    'a/webapp/controller/App.controller.js': `sap.ui.define(["sap/m/MessageBox"], Box => ({
      show(oBundle) { Box.error(oBundle.getText("failed")); }
    }));`,
    'b/webapp/manifest.json': manifest({}, { title: '{{title}}' }),
    'b/webapp/i18n/i18n.properties': 'save=Save\nfailed=Failed',
    'b/webapp/notify.ts': 'import Toast from "sap/m/MessageToast"; Toast.show("Welcome");',
  });
  const result = app.json();
  expect(rules(result)).toEqual(['missing-i18n-key', 'missing-i18n-key', 'missing-i18n-key', 'i18n-text']);
  expect(result.findings[0].message).toContain('failed');
  expect(result.findings[1].message).toContain('save');
  expect(result.findings[2].message).toContain('title');
  expect(app.json('a/webapp/view').findings).toEqual([]);
});

test('checks globals, private access, console, unused declarations and control flow with scope awareness', ({}, info) => {
  const app = project(info, {
    'controller/X.controller.js': `/* global ThirdParty */
sap.ui.define([], function () {
    const sUnused = "not used";
    function shadow(window, console) { console.log(window.local); }
    return {
        run(oModel) {
            this._own();
            oModel["_external"]();
            console.log(ThirdParty);
            missing = true;
            return shadow;
            alert("Oops");
        }
    };
});`,
  });
  const result = app.json();
  expect(result.errors).toBe(1);
  expect(rules(result)).toEqual(['unused-binding', 'private-member', 'no-console-log',
    'undeclared-variable', 'native-browser-api', 'unreachable-code']);
  expect(result.findings[3]).toMatchObject({ line: 10, column: 13 });
});

test('checks lifecycle, lazy fragments, XML preference and Core model assignment', ({}, info) => {
  const app = project(info, {
    'webapp/controller/Order.controller.js': `sap.ui.define(["sap/ui/core/Fragment"], F => ({
      onExit() {},
      onInit: function () {
        const oCore = sap.ui.getCore();
        oCore.setModel(this.oData);
        F.load({type:"JS"});
        this.loadFragment({name:"demo.Edit"});
      }
    }));`,
    'webapp/view/Bad.fragment.html': '<section></section>',
    'webapp/view/Bad.view.xml': '<Popover id="popup" xmlns="sap.m"/>',
    'webapp/fragment/Good.fragment.xml': '<Dialog id="dialog" xmlns="sap.m"/>',
  });
  const result = app.json();
  expect(rules(result)).toEqual(['lifecycle-order', 'no-get-core', 'no-core-model', 'lazy-fragment',
    'xml-fragment', 'lazy-fragment', 'xml-fragment', 'dialog-fragment']);
  app.write('webapp/controller/Order.controller.js', `sap.ui.define([], () => ({
    onInit() { this.getView().setModel(this.oData); },
    onBeforeRendering() {}, onAfterRendering() {}, onExit() {},
    onEdit() { return this.loadFragment({name:"demo.Edit"}); }
  }));`);
  expect(app.json('webapp/controller').findings).toEqual([]);
});

test('reports writes inside iterator callbacks and loops, with constants and duplicate code', ({}, info) => {
  const app = project(info, {
    'Example.ts': `export function update(oModel, aRows) {
    for (const row of aRows) oModel.update(row);
    aRows.forEach(row => oModel.delete(row));
    while (oModel.pending) oModel.modify();
    if (oModel.state === "READY") oModel.submitChanges();
    oModel.update(aRows);
}
export function one(oItem) {oItem.a();oItem.b();oItem.c();}
export function two(oItem) {oItem.a();oItem.b();oItem.c();}`,
    '.ui5-bestpractice-lint.json': '{"maxFunctionLines":5}',
  });
  expect(rules(app.json())).toEqual(['modularize', 'write-in-loop', 'write-in-loop', 'write-in-loop',
    'prefer-constant', 'duplicate-code']);
});

test('reports unformatted code, repeated inline explanations and advisory naming', ({}, info) => {
  const app = project(info, {
    'webapp/misc/Bad.controller.ts': `export class Example {
    enabled = true;
    count() {
        const total=22;
        this.refreshData(); // refresh data
        return total;
    }
}`,
  });
  expect(rules(app.json())).toEqual(['file-location', 'hungarian-notation', 'hungarian-notation',
    'formatting', 'redundant-comment']);
  app.write('team.json', JSON.stringify({ hungarianNotation: false }));
  expect(rules(app.json('--config', 'team.json'))).toEqual(['file-location', 'formatting', 'redundant-comment']);
});

test('detects DOM writes and handlers, raw browser navigation and endpoint building', ({}, info) => {
  const app = project(info, {
    'X.ts': `export function navigate(oNode, sPath) {
       oNode.innerHTML = sPath;
       oNode.addEventListener("click", () => this.onSave());
       window.location.href = "https://example.org/sales/" + sPath;
       return fetch("/api/rows");
    }`,
  });
  const result = app.json();
  expect(rules(result)).toEqual(expect.arrayContaining(['dom-manipulation', 'dom-events', 'use-routing',
    'url-manipulation', 'native-browser-api', 'hardcoded-url']));
  app.write('X.ts', 'export function navigate(oRouter) { oRouter.navTo("Sales"); }');
  expect(app.json().findings).toEqual([]);
});

test('separates action feedback and progress, accepting busy state in a model', ({}, info) => {
  const app = project(info, {
    'X.ts': `import MessageBox from "sap/m/MessageBox";
    export class X {
      async onSave() { await this.save(); }
      async onLoad() { await this.load(); MessageBox.show(this.message); }
      async onSync() { this.getView().setBusy(true); await this.sync(); }
      async onPost() { this.getModel().setProperty("/busy", true); await this.post(); }
    }`,
  });
  expect(rules(app.json())).toEqual(['action-feedback', 'busy-indicator']);
});

test('checks MVC, configurable library approvals, namespaces, jQuery and initial dependencies', ({}, info) => {
  const app = project(info, {
    '.ui5-bestpractice-lint.json': JSON.stringify({
      approvedLibraries: ['lodash'], forbiddenNamespaces: ['corp.legacy'], globals: ['External'],
    }),
    'webapp/model/Orders.ts': `import "sap/m/Text";
      import "sap/ui/table/Table";
      import "lodash/fp";
      import "third-party";
      import "jquery";
      import "corp/legacy/Old";
      External.read();
      sap.ui.require(["sap/m/Dialog"], Dialog => Dialog.open());`,
    'webapp/view/App.view.xml': '<x:Button xmlns:x="sap.ui.commons" id="old"/>',
  });
  const result = app.json();
  expect(rules(result)).toEqual(['mvc-separation', 'initial-dependencies', 'library-approval', 'ui5-jquery',
    'restricted-namespace', 'library-approval', 'mvc-separation', 'restricted-namespace']);
  expect(result.findings[2].message).toContain('third-party');
  app.write('.ui5-bestpractice-lint.json', '{"approvedLibraries":true}');
  expect(app.run()).toMatchObject({ status: 2, stderr: expect.stringContaining('Invalid configuration') });
});

test('uses CSS tokens and checks each selector in a group and media query', ({}, info) => {
  const app = project(info, {
    'webapp/css/app.css': `/* body { color: red } */
.kb-button {content: ".sapMText"; color:#fff}
@media (max-width:40em) {
    .kb-list .sapMBtnInner, .kb-list input, #__xmlview0--id, .plain {color:blue}
}
@keyframes slide { from {opacity:0} to {opacity:1} }`,
    '.ui5-bestpractice-lint.json': '{"cssPrefixes":["kb-"]}',
  });
  const result = app.json();
  expect(rules(result)).toEqual(['css-control-class', 'css-dom-element', 'css-generated-id',
    'css-namespace', 'css-namespace']);
  expect(result.findings.every(f => f.line === 4)).toBe(true);
  app.write('webapp/css/app.css', '.kb-panel:hover, .kb-box .child { background: #abc; }');
  expect(app.json().findings).toEqual([]);
});

test('recognizes UI5 bootstrap and catches inline code and external library scripts', ({}, info) => {
  const app = project(info, {
    'webapp/index.html': `<!-- <script>ignored()</script> -->
      <script src="https://ui5.sap.com/resources/sap-ui-core.js"></script>
      <script src="./jquery-3.6.min.js"></script>
      <script src="https://cdn.example/example.js"></script>
      <script type="application/json">{"demo":true}</script>
      <script>startApp()</script><body onload="run()"></body>`,
  });
  expect(rules(app.json())).toEqual(['ui5-jquery', 'library-approval', 'hardcoded-url', 'minimal-index', 'dom-events']);
});

test('detects duplicate service models, absent routes, device models and fixed layouts per app', ({}, info) => {
  const app = project(info, {
    'webapp/manifest.json': manifest({
      models: { '': { dataSource: 'main' }, copy: { dataSource: 'alias' } },
    }, { dataSources: { main: { uri: '/orders/' }, alias: { uri: '/orders' } } }),
    'webapp/Component.js': 'sap.ui.define([], () => ({}));',
    'webapp/view/Home.view.xml': '<Page xmlns="sap.m" id="home" width="900px"/>',
    'webapp/view/More.view.xml': '<Page xmlns="sap.m" id="more"/>',
  });
  expect(rules(app.json())).toEqual(['device-model', 'one-odata-model', 'responsive-layout', 'use-routing']);
  app.write('webapp/manifest.json', manifest({
    routing: { routes: [{ name: 'more' }] },
    models: { device: { type: 'sap.ui.model.json.JSONModel' } },
  }));
  app.write('webapp/view/Home.view.xml', '<Page xmlns="sap.m" id="home" width="100%"/>');
  expect(app.json('--strict').findings).toEqual([]);
});

test('compares OData constructor aliases to the manifest without treating existing links as URL building', ({}, info) => {
  const app = project(info, {
    'webapp/manifest.json': manifest({ models: { '': { dataSource: 'orders' } } },
      { dataSources: { orders: { type: 'OData', uri: '/orders/' } } }),
    'webapp/model/client.ts': `import Model from "sap/ui/model/odata/v4/ODataModel";
      export function orders() { return new Model({ "serviceUrl": "/orders/?language=en" }); }
      export function render(sUrl, window) {
        window.location.href = sUrl;
        return "<a href='" + sUrl + "'>";
      }`,
  });
  expect(rules(app.json())).toEqual(['hardcoded-url', 'one-odata-model']);
  app.write('webapp/model/client.ts', 'export function orders(oComponent) { return oComponent.getModel(); }');
  expect(app.json('--strict').findings).toEqual([]);
});

test('distinguishes personal naming preferences, app globals and controller data access', ({}, info) => {
  const app = project(info, {
    'webapp/controller/Files.controller.js': `sap.ui.define([], () => ({
        load() {
          const oState = { pending: true, aFiles: [] };
          this._state = oState;
          globalThis.lastState = oState;
          return fetch("/api/items");
        }
    }));`,
  });
  expect(rules(app.json())).toEqual(['hungarian-notation', 'global-variable', 'mvc-separation', 'hardcoded-url']);
  app.write('webapp/controller/Files.controller.js', `sap.ui.define([], () => ({
      load(oService) {
        const oState = { bPending: true, aFiles: [] };
        return oService.list(oState);
      }
  }));`);
  expect(app.json('--strict').findings).toEqual([]);
});
