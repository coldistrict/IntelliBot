// The pages are plain files, so an id travels in the query instead of the path.
export function analysisPath(id: number | string) {
  return `/analyses/view?${new URLSearchParams({ id: String(id) })}`;
}

export function marketPath(id: string, settings?: Record<string, string>) {
  return `/markets/view?${new URLSearchParams({ id, ...settings })}`;
}
