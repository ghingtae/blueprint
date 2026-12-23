import type { Plugin } from "vite";

/** 빌드를 시작할 때 구조를 검사한다. 위반이 있거나 검사하지 못하면 빌드가 실패한다. */
export function bcode(): Plugin;
