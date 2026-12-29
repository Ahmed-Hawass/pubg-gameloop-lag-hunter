// storage: real Lucide hard-drive hero plus temp files sliding out (Lucide
// paths, ISC) composed on our hand-drawn blob. Only the blob and chips are
// drawn here; hero geometry comes from Lucide releases. The chips are the
// cleanup story (temp files leaving the drive). Single accent, reserved for
// the leading chip only.
//
// MUST: canvas 0..1024, no <text>, no external assets, no href, keep
// gradient/filter/clip/mask IDs prefixed with "spot-".
// FREE: everything else (concept, colors, weights, theme handling, motion).
// Colors ride the .spot-* classes (pages.css), which read the live design
// tokens, so the art follows the chosen accent and theme without swapping
// files.

import type { ReactNode } from "react";

export function draw(motion: boolean): ReactNode {
  // Blob stage: same three-lobe union language as the other cards, tilted
  // on a diagonal (no horizontal or vertical side, apex kicked right) so
  // the pose reads dynamic next to the axis-aligned cards. One union fill,
  // no internal seams.
  const blobShapes = (
    <>
      <circle cx={655} cy={345} r={245} />
      <circle cx={340} cy={540} r={250} />
      <circle cx={560} cy={760} r={230} />
    </>
  );
  return (
    <>
      <g className="spot-stage">
        {blobShapes}
      </g>

      {/* Real Lucide hard-drive (lucide-static, ISC), 24-grid geometry mapped
          onto our canvas in a bold stroke */}
      <g
        className="spot-body-line"
        strokeWidth={2.6}
        strokeLinecap="round"
        strokeLinejoin="round"
        transform="translate(512 505) scale(27) translate(-12 -12)"
      >
        <path d="M10 16h.01" />
        <path d="M2.212 11.577a2 2 0 0 0-.212.896V18a2 2 0 0 0 2 2h16a2 2 0 0 0 2-2v-5.527a2 2 0 0 0-.212-.896L18.55 5.11A2 2 0 0 0 16.76 4H7.24a2 2 0 0 0-1.79 1.11z" />
        <path d="M21.946 12.013H2.054" />
        <path d="M6 16h.01" />
      </g>

      {/* Temp files leaving the drive: small opaque chips (opaque, so the
          drive strokes behind cannot tangle with them), sliding out and
          fading with staggered begins so one chip is always on the move.
          SMIL stays inside the inline SVG. The drive itself stays
          still and readable. */}
      <g transform="translate(580 600)">
        <g>
          {motion ? (
            <animateTransform
              attributeName="transform"
              type="translate"
              values="0 0; 170 150; 170 150"
              keyTimes="0; 0.7; 1"
              calcMode="spline"
              keySplines="0.4 0 0.6 1; 0.4 0 0.6 1"
              dur="3s"
              begin="0s"
              repeatCount="indefinite"
            />
          ) : null}
          <rect x={-42} y={-28} width={84} height={56} rx={14} className="spot-body">
            {motion ? (
              <animate
                attributeName="opacity"
                values="0; 0.95; 0.95; 0"
                keyTimes="0; 0.15; 0.7; 1"
                dur="3s"
                begin="0s"
                repeatCount="indefinite"
              />
            ) : null}
          </rect>
        </g>
      </g>
      <g transform="translate(540 645)">
        <g>
          {motion ? (
            <animateTransform
              attributeName="transform"
              type="translate"
              values="0 0; 150 125; 150 125"
              keyTimes="0; 0.7; 1"
              calcMode="spline"
              keySplines="0.4 0 0.6 1; 0.4 0 0.6 1"
              dur="3s"
              begin="1s"
              repeatCount="indefinite"
            />
          ) : null}
          <rect x={-42} y={-28} width={84} height={56} rx={14} className="spot-body">
            {motion ? (
              <animate
                attributeName="opacity"
                values="0; 0.95; 0.95; 0"
                keyTimes="0; 0.15; 0.7; 1"
                dur="3s"
                begin="1s"
                repeatCount="indefinite"
              />
            ) : null}
          </rect>
        </g>
      </g>
      <g transform="translate(615 560)">
        <g>
          {motion ? (
            <animateTransform
              attributeName="transform"
              type="translate"
              values="0 0; 185 165; 185 165"
              keyTimes="0; 0.7; 1"
              calcMode="spline"
              keySplines="0.4 0 0.6 1; 0.4 0 0.6 1"
              dur="3s"
              begin="2s"
              repeatCount="indefinite"
            />
          ) : null}
          <rect x={-42} y={-28} width={84} height={56} rx={14} className="spot-accent">
            {motion ? (
              <animate
                attributeName="opacity"
                values="0; 0.95; 0.95; 0"
                keyTimes="0; 0.15; 0.7; 1"
                dur="3s"
                begin="2s"
                repeatCount="indefinite"
              />
            ) : null}
          </rect>
        </g>
      </g>

      {/* Real Lucide sparkle (Lucide paths, ISC), filled, breathing on the
          stage */}
      <path
        d="M11.017 2.814a1 1 0 0 1 1.966 0l1.051 5.558a2 2 0 0 0 1.594 1.594l5.558 1.051a1 1 0 0 1 0 1.966l-5.558 1.051a2 2 0 0 0-1.594 1.594l-1.051 5.558a1 1 0 0 1-1.966 0l-1.051-5.558a2 2 0 0 0-1.594-1.594l-5.558-1.051a1 1 0 0 1 0-1.966l5.558-1.051a2 2 0 0 0 1.594-1.594z"
        transform="translate(210 770) scale(4.2) translate(-12 -12)"
        className="spot-primary"
      >
        {motion ? (
          <animate
            attributeName="opacity"
            values="1; 0.35; 1"
            dur="2.4s"
            repeatCount="indefinite"
          />
        ) : null}
      </path>
    </>
  );
}
