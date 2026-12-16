// Stands in for bindings/wasm/pkg/web when the WASM package was not built
// (a docs-only build): the playground then says so instead of failing the
// site build. CI builds the package before the site (.github/workflows/docs.yml).
export default async function init(): Promise<never> {
  throw new Error('bloomcast WASM package not built')
}
export class Engine {}
export function version(): string {
  return 'missing'
}
