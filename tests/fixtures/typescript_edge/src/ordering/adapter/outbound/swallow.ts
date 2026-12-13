export async function load() {
  try {
    await fetch('/x')
  } catch (e) {}
  try { run() } catch (e) { report(e) }
}
