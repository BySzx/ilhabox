import { Show, type JSX } from "solid-js";
export type Mood = "idle" | "busy" | "happy" | "sleep" | "look";

export const CLAWD_ORANGE = "#D97757";
const EYE = "#2b1a12";

type Props = { mood?: Mood; size?: number; glow?: boolean; class?: string };

/**
 * Clawd, the Claude Code pixel mascot (own drawing, 16×10 grid).
 * Only the eyes/body move, via CSS transforms on SVG groups (compositor-friendly).
 */
export function Clawd(p: Props): JSX.Element {
  const size = () => p.size ?? 22;
  const mood = () => p.mood ?? "look";
  return (
    <svg
      class={`clawd clawd-${mood()}${p.glow ? " glow" : ""} ${p.class ?? ""}`}
      width={size() * 1.6}
      height={size()}
      viewBox="0 0 16 10"
      shape-rendering="crispEdges"
      aria-label="Clawd"
    >
      <g class="clawd-body" fill={CLAWD_ORANGE}>
        <rect x="2" y="0" width="12" height="8" />
        <rect x="0" y="3" width="2" height="2" />
        <rect x="14" y="3" width="2" height="2" />
        <rect x="3" y="8" width="1" height="2" />
        <rect x="5" y="8" width="1" height="2" />
        <rect x="10" y="8" width="1" height="2" />
        <rect x="12" y="8" width="1" height="2" />
        <g class="clawd-eyes" fill={EYE}>
          <Show
            when={mood() === "happy"}
            fallback={
              <>
                <rect class="clawd-eye" x="4" y="2" width="1" height="2" />
                <rect class="clawd-eye" x="11" y="2" width="1" height="2" />
              </>
            }
          >
            <rect x="3.5" y="3" width="1" height="1" />
            <rect x="4.5" y="2" width="1" height="1" />
            <rect x="5.5" y="3" width="1" height="1" />
            <rect x="9.5" y="3" width="1" height="1" />
            <rect x="10.5" y="2" width="1" height="1" />
            <rect x="11.5" y="3" width="1" height="1" />
          </Show>
        </g>
      </g>
    </svg>
  );
}
