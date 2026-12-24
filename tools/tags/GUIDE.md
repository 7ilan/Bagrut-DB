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
9. For the 3 and 4 unit papers and paper 1 of 5 units:
   - `topics` by what the question is, not by the chapter heading. Main topic for a function to investigate: the family
     (`polynomial-functions`, `rational-functions`, `root-functions`, `trigonometric-functions`, ...). Sine and cosine laws or
     right triangles in a plane figure: `plane-trigonometry`; proofs with similarity or circles: `plane-geometry`; a box or
     pyramid: `solid-trigonometry` + the solid. Points, lines and circles with coordinates: `analytic-geometry`.
   - Parabola and line as graphs of functions (3 units): `quadratic-functions` with `parabola-graph` (and `linear-function-graph`).
     The slug `parabola` is only for the conic section of 5 units.
   - `word-problems` for motion, work, buying and selling, percentages in a story; it is a second topic beside `probability`,
     `sequences` or `growth-decay` only if a real part is a word problem. Growth by a fixed percentage is `growth-decay` + `percentages`.
   - Loans, mortgages, salaries, taxes, currency, comparing price offers: `financial-mathematics`.
     Reading a given graph, table or chart: `graph-reading` + `reading-graph` or `chart`. Mean, deviation, normal curve: `statistics`.
   - Always tag when they take part: `optimization`, `area-integral`, `tangent-line`, `asymptote`, `extremum`,
     `conditional-probability`, `binomial`, `normal-distribution`, `arithmetic-sequence`, `geometric-sequence`, `infinite-series`,
     `sequence-sum`, `similarity`, `sine-law`, `cosine-law`, `area-perimeter`, `derivative-graph`, `parameter`.
   - Linear programming (constraints, feasible region, objective function): topic `linear-programming`, content `linear-programming`.
     One-step chance (a die, a raffle, a pie chart): content `simple-probability`. A geometric or motion problem that asks for the
     largest or smallest value: `optimization` always; its topic is the family of the function that is differentiated.
