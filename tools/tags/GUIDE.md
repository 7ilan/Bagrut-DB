# How questions are tagged

One entry per question, in `data/tags/{exam_id}.json` (format: `docs/PLAN.md`, vocabulary: `data/taxonomy.json`).
Only questions whose `same_as` is null are tagged by hand; `fill.py` copies the entry to the identical twins.

1. Look at the picture `data/cuts/{question_id}.png` and read the whole question, all its parts.
2. Solve it far enough to know what it is about. Tag what the solution needs or produces, also when it is never named:
   a locus that turns out to be an ellipse gets `ellipse`; an equation of a circle in disguise gets `circle`.
   Work the locus / curve out; do not guess it from the look of the text.
3. `topics`: the first is the main one, the one a teacher would print as the title. Add others only when a real part
   of the question belongs to them. A question on f(x)=ln(...) is `logarithmic-functions`; with e^x or a^x
   `exponential-functions`; growth and decay word problems are `growth-decay`, not `exponential-functions`.
4. `contents`: everything a teacher might filter by and be happy to find this question. Not passing steps:
   solving a small quadratic on the way does not earn `quadratic-equation`; writing one line equation in a conic
   question does not earn `line`. Usually 2 to 6. An ellipse, parabola, hyperbola or circle that takes real part is
   always tagged. In complex-number questions use `circle` / `ellipse` only if the curve itself is investigated,
   and `complex-locus` for loci in the Gauss plane.
5. `summary`: one short Hebrew line in our own words, about 5 to 14 words, naming the givens and what is asked. Never copy a sentence.
6. `confidence: low` with a reason in `note` (Hebrew or English) when the picture is unclear, or the tags could reasonably differ.
7. Use existing slugs only. A missing notion that several questions need: report it, do not add it.
8. Conventions: nth-root questions get both `polar-form` and `de-moivre`; any question with a plane equation or a line
   equation in space gets `algebraic-vectors`; hyperbola asymptotes get `asymptote`; tangents to circles and parabolas
   get `tangent-to-conic`; triangular pyramids are `pyramid`; a parallelepiped is `prism`.
