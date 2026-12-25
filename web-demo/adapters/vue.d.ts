import type { Xlsx6Session } from '../dist/index.js';

export declare function createXlsx6VueAdapter(Vue: any): {
  Xlsx6StudioVue: Record<string, any>;
  useXlsx6Session: (options?: Record<string, any>) => {
    session: { value: Xlsx6Session | null };
    state: { value: Record<string, any> | null };
    error: { value: Error | null };
  };
};
