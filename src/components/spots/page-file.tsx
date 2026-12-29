// page-file: real Lucide file-sliders hero (lucide-static paths, ISC) with
// our twist, over a hand-drawn blob with a tilted RAM module behind. Only
// the blob and knob are drawn here; file and RAM geometry comes from Lucide
// releases. The thin bottom tick is replaced by a fat accent disc that
// slides along its track (the customization story); the top tick keeps a
// small primary rivet. Single accent, reserved for the sliding knob only.
//
// MUST: canvas 0..1024, no <text>, no external assets, no href, keep
// gradient/filter/clip/mask IDs prefixed with "spot-".
// FREE: everything else (concept, colors, weights, theme handling, motion).
// Colors ride the .spot-* classes (pages.css), which read the live design
// tokens, so the art follows the chosen accent and theme without swapping
// files.

import type { ReactNode } from "react";

export function draw(motion: boolean): ReactNode {
  // Blob stage: same three-lobe union language as system-tweaks, shifted so
  // the two cards do not look like copies. One union fill, no internal seams.
  const blobShapes = (
    <>
      <circle cx={400} cy={540} r={250} />
      <circle cx={630} cy={400} r={240} />
      <circle cx={590} cy={690} r={225} />
    </>
  );
  return (
    <>
      <g className="spot-stage">
        {blobShapes}
      </g>

      {/* Real Lucide memory-stick (lucide-static, ISC) tilted behind the
          file, tail breaking past the stage like the wrench on
          system-tweaks. Thinner stroke so it stays the second voice. */}
      <g
        className="spot-body-line"
        strokeWidth={2.2}
        strokeLinecap="round"
        strokeLinejoin="round"
        transform="translate(220 620) rotate(-14) scale(11) translate(-12 -12)"
      >
        <rect x="2" y="6" width="20" height="10" rx="2" />
        <path d="M12 12v-2" />
        <path d="M12 18v-2" />
        <path d="M16 12v-2" />
        <path d="M16 18v-2" />
        <path d="M2 11h1.5" />
        <path d="M20 18v-2" />
        <path d="M20.5 11H22" />
        <path d="M4 18v-2" />
        <path d="M8 12v-2" />
        <path d="M8 18v-2" />
      </g>

      {/* Halo: the file outline redrawn wide in stage color so the RAM lines
          pass behind the hero without tangling. Invisible on the blob. */}
      <g
        className="spot-stage-line"
        strokeWidth={4.4}
        strokeLinecap="round"
        strokeLinejoin="round"
        transform="translate(512 500) scale(27) translate(-12 -12)"
      >
        <path d="M6 22a2 2 0 0 1-2-2V4a2 2 0 0 1 2-2h8a2.4 2.4 0 0 1 1.704.706l3.588 3.588A2.4 2.4 0 0 1 20 8v12a2 2 0 0 1-2 2z" />
      </g>

      {/* Real Lucide file-sliders hero (lucide-static, ISC), 24-grid geometry
          mapped onto our canvas in a bold stroke. Bottom tick omitted: the
          accent disc below rides that track instead. */}
      <g
        className="spot-body-line"
        strokeWidth={2.6}
        strokeLinecap="round"
        strokeLinejoin="round"
        transform="translate(512 500) scale(27) translate(-12 -12)"
      >
        <path d="M6 22a2 2 0 0 1-2-2V4a2 2 0 0 1 2-2h8a2.4 2.4 0 0 1 1.704.706l3.588 3.588A2.4 2.4 0 0 1 20 8v12a2 2 0 0 1-2 2z" />
        <path d="M14 2v5a1 1 0 0 0 1 1h5" />
        <path d="M8 12h8" />
        <path d="M10 11v2" />
        <path d="M8 17h8" />
      </g>

      {/* Knobs in Lucide space: static primary rivet on the top track, fat
          accent disc sliding on the bottom track (SMIL stays inside the
          inline SVG) */}
      <g transform="translate(512 500) scale(27) translate(-12 -12)">
        <circle cx={10} cy={12} r={0.95} className="spot-primary" />
        <g>
          {motion ? (
            <animateTransform
              attributeName="transform"
              type="translate"
              values="-1.5 0; 1.5 0; -1.5 0"
              keyTimes="0; 0.5; 1"
              calcMode="spline"
              keySplines="0.4 0 0.6 1; 0.4 0 0.6 1"
              dur="4s"
              repeatCount="indefinite"
            />
          ) : null}
          <circle cx={14} cy={17} r={1.7} className="spot-accent" />
        </g>
      </g>

      {/* Real Lucide sparkle (lucide-static, ISC), filled, breathing on the
          stage */}
      <path
        d="M11.017 2.814a1 1 0 0 1 1.966 0l1.051 5.558a2 2 0 0 0 1.594 1.594l5.558 1.051a1 1 0 0 1 0 1.966l-5.558 1.051a2 2 0 0 0-1.594 1.594l-1.051 5.558a1 1 0 0 1-1.966 0l-1.051-5.558a2 2 0 0 0-1.594-1.594l-5.558-1.051a1 1 0 0 1 0-1.966l5.558-1.051a2 2 0 0 0 1.594-1.594z"
        transform="translate(190 230) scale(4.2) translate(-12 -12)"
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
