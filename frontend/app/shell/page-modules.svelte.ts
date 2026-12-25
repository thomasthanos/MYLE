import type { Component } from "svelte";
import { errorMessage } from "../../lib/errors";

/** UI modules are shared by foreground navigation and background preloading. */
export class PageModules<Props extends Record<string, unknown> = {}> {
  loaded = $state.raw<Record<string, Component<Props> | undefined>>({});
  errors = $state.raw<Record<string, string | undefined>>({});
  #pending = new Map<string, Promise<void>>();

  load(id: string, module: () => Promise<{ default: Component<Props> }>): Promise<void> {
    if (this.loaded[id]) return Promise.resolve();
    const pending = this.#pending.get(id);
    if (pending) return pending;
    this.errors = { ...this.errors, [id]: undefined };
    const request = Promise.resolve()
      .then(module)
      .then(({ default: component }) => {
        this.loaded = { ...this.loaded, [id]: component };
        this.errors = { ...this.errors, [id]: undefined };
      }, (error: unknown) => {
        this.errors = { ...this.errors, [id]: errorMessage(error) };
      })
      .finally(() => this.#pending.delete(id));
    this.#pending.set(id, request);
    return request;
  }
}
