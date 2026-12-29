// gaming: real Lucide gamepad-2 hero plus a zap bolt (Lucide paths, ISC)
// composed on our hand-drawn blob. Only the blob is drawn here; hero
// geometry comes from Lucide releases. The bolt is the performance story
// (game tweaks that free GPU and disk mid-match). Single accent, reserved
// for the bolt only.
//
// MUST: canvas 0..1024, no <text>, no external assets, no href, keep
// gradient/filter/clip/mask IDs prefixed with "spot-".
// FREE: everything else (concept, colors, weights, theme handling, motion).
// Colors ride the .spot-* classes (pages.css), which read the live design
// tokens, so the art follows the chosen accent and theme without swapping
// files.

import type { ReactNode } from "react";

export function draw(motion: boolean): ReactNode {
  // Blob stage: same three-lobe union language as the other cards, shifted
  // so no two cards look like copies. One union fill, no internal seams.
  const blobShapes = (
    <>
      <circle cx={410} cy={500} r={245} />
      <circle cx={610} cy={410} r={240} />
      <circle cx={600} cy={700} r={230} />
    </>
  );
  return (
    <>
      <g className="spot-stage">
        {blobShapes}
      </g>

      {/* Real Lucide gamepad-2 (Lucide paths, ISC), 24-grid geometry mapped
          onto our canvas in a bold stroke */}
      <g
        className="spot-body-line"
        strokeWidth={2.6}
        strokeLinecap="round"
        strokeLinejoin="round"
        transform="translate(512 510) scale(27) translate(-12 -12)"
      >
        <path d="M17.32 5H6.68a4 4 0 0 0-3.978 3.59c-.006.052-.01.101-.017.152C2.604 9.416 2 14.456 2 16a3 3 0 0 0 3 3c1 0 1.5-.5 2-1l1.414-1.414A2 2 0 0 1 9.828 16h4.344a2 2 0 0 1 1.414.586L17 18c.5.5 1 1 2 1a3 3 0 0 0 3-3c0-1.545-.604-6.584-.685-7.258-.007-.05-.011-.1-.017-.151A4 4 0 0 0 17.32 5z" />
        <path d="M6 11h4" />
        <path d="M8 9v4" />
        <path d="M15 12h.01" />
        <path d="M18 10h.01" />
      </g>

      {/* Real Lucide zap bolt (Lucide paths, ISC), filled accent seated on
          the pad heart with the tail breaking past the hero and stage.
          Flashing gently in motion (SMIL travels inside the exported file) */}
      <g transform="translate(700 640) rotate(15) scale(18) translate(-12 -12)">
        <g>
          {motion ? (
            <animate
              attributeName="opacity"
              values="1; 0.55; 1"
              dur="1.6s"
              repeatCount="indefinite"
            />
          ) : null}
          <path
            d="M15.914 4a1.5 1.5 0 0 0-2.474-1.561l-9 9A1.5 1.5 0 0 0 5.5 14h4.002a.5.5 0 0 1 .471.666L8.086 20a1.5 1.5 0 0 0 2.475 1.56l9-9A1.5 1.5 0 0 0 18.5 10h-3.997a.5.5 0 0 1-.472-.667z"
            className="spot-accent"
          />
        </g>
      </g>

      {/* Real Lucide sparkle (Lucide paths, ISC), filled, breathing on the
          stage */}
      <path
        d="M11.017 2.814a1 1 0 0 1 1.966 0l1.051 5.558a2 2 0 0 0 1.594 1.594l5.558 1.051a1 1 0 0 1 0 1.966l-5.558 1.051a2 2 0 0 0-1.594 1.594l-1.051 5.558a1 1 0 0 1-1.966 0l-1.051-5.558a2 2 0 0 0-1.594-1.594l-5.558-1.051a1 1 0 0 1 0-1.966l5.558-1.051a2 2 0 0 0 1.594-1.594z"
        transform="translate(200 810) scale(4.2) translate(-12 -12)"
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
