/** @type {{ [require('../infrastructure/key.js').key]: string }} */
let a;
/** @import X from require?.('../infrastructure/chain.js') */
let b;
/** @type {{ [() => { export * from '../infrastructure/statement.js' }]: string }} */
let c;
/** @type {import(​'../infrastructure/space.js').T} */
let d;
/** @import { X } from () => { try { foo() } catch {} } */
let e;
/** @import { 'a-b' as A } from './local.js' */
let f;
/** @type {import('\u{2e}\u002e/infrastructure/escape.js').T} */
let g;
export { a, b, c, d, e, f, g };
