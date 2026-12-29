// clean-temp: real Lucide trash-2 hero plus file chips flying up and out
// (Lucide paths, MIT, Feather derived) composed on our hand-drawn blob.
// Only the blob and chips are drawn here; hero geometry comes from Lucide
// releases. The chips are the cleanup story (junk leaving the bin for
// good). Single accent, reserved for the leading chip only.
// See `THIRD_PARTY.md` for the license notices that travel with this art.
//
// MUST: canvas 0..1024, no <text>, no external assets, no href, keep
// gradient/filter/clip/mask IDs prefixed with "spot-".
// FREE: everything else (concept, colors, weights, theme handling, motion).
// Colors ride the .spot-* classes (pages.css), which read the live design
// tokens, so the art follows the chosen accent and theme without swapping
// files.

import type { ReactNode } from "react";

export function draw(motion: boolean): ReactNode {
  // Blob stage: same three-lobe union language, settled low and wide
  // (mass at the floor under the tall bin) so the pose differs from the
  // diagonal storage and crowned monitor pieces. One union fill, no
  // internal seams.
  const blobShapes = (
    <>
      <circle cx={330} cy={640} r={250} />
      <circle cx={660} cy={660} r={245} />
      <circle cx={510} cy={420} r={225} />
    </>
  );

  // File chips escaping upward: small opaque rects (opaque, so the bin
  // strokes behind cannot tangle with them), rising and fading with
  // staggered begins so one file is always leaving. SMIL stays inside the
  // inline SVG. The bin itself stays still and readable.
  const chip = (x: number, y: number, dx: number, begin: string, tone: string) => (
    <g transform={`translate(${x} ${y})`}>
      <g>
        {motion ? (
          <animateTransform
            attributeName="transform"
            type="translate"
            values={`0 0; ${dx} -160; ${dx} -160`}
            keyTimes="0; 0.7; 1"
            calcMode="spline"
            keySplines="0.4 0 0.6 1; 0.4 0 0.6 1"
            dur="3s"
            begin={begin}
            repeatCount="indefinite"
          />
        ) : null}
        <rect x={-40} y={-26} width={80} height={52} rx={13} className={tone}>
          {motion ? (
            <animate
              attributeName="opacity"
              values="0; 0.95; 0.95; 0"
              keyTimes="0; 0.15; 0.7; 1"
              dur="3s"
              begin={begin}
              repeatCount="indefinite"
            />
          ) : null}
        </rect>
      </g>
    </g>
  );

  return (
    <>
      <g className="spot-stage">
        {blobShapes}
      </g>

      {/* Real Lucide trash-2 (Lucide paths, ISC), 24-grid geometry mapped
          onto our canvas in a bold stroke */}
      <g
        className="spot-body-line"
        strokeWidth={2.6}
        strokeLinecap="round"
        strokeLinejoin="round"
        transform="translate(512 530) scale(27) translate(-12 -12)"
      >
        <path d="M10 11v6" />
        <path d="M14 11v6" />
        <path d="M19 6v14a2 2 0 0 1-2 2H7a2 2 0 0 1-2-2V6" />
        <path d="M3 6h18" />
        <path d="M8 6V4a2 2 0 0 1 2-2h4a2 2 0 0 1 2 2v2" />
      </g>

      {chip(430, 420, -90, "0s", "spot-body")}
      {chip(560, 400, 40, "1s", "spot-body")}
      {chip(610, 450, 150, "2s", "spot-accent")}

      {/* Real Lucide sparkle (Lucide paths, ISC), filled, breathing on the
          stage */}
      <path
        d="M11.017 2.814a1 1 0 0 1 1.966 0l1.051 5.558a2 2 0 0 0 1.594 1.594l5.558 1.051a1 1 0 0 1 0 1.966l-5.558 1.051a2 2 0 0 0-1.594 1.594l-1.051 5.558a1 1 0 0 1-1.966 0l-1.051-5.558a2 2 0 0 0-1.594-1.594l-5.558-1.051a1 1 0 0 1 0-1.966l5.558-1.051a2 2 0 0 0 1.594-1.594z"
        transform="translate(790 760) scale(4.2) translate(-12 -12)"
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
