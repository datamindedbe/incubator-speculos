---
theme: ./theme
title: 'SpeculOS: read the map, not the code'
layout: cover
date: Innovation days 2026Q4
---

# SpeculOS: read the map, not the code

How we keep understanding systems that agents write

<!--
Two days on one question: what do people still need to understand when agents write the code?
-->

---
tag: The question
source: 'Peter Naur, <a href="https://gist.github.com/onlurking/fc5c81d18cfce9ff81bc968a7f342fb1">Programming as Theory Building</a> (1985). The table is our own expectation'
---

# When agents write and review the code, how do we keep a good mental model?

<div class="shift">
  <div></div><div class="h">Yesterday</div><div class="h">Today</div><div class="h">Where we are heading</div>
  <div class="r">Write the code</div><div class="c">People</div><div class="c a">Agents, with people</div><div class="c a">Agents</div>
  <div class="r">Review the code</div><div class="c">People</div><div class="c">People</div><div class="c a">Agents and tests</div>
  <div class="r">Decide how it fits together</div><div class="c">People</div><div class="c">People</div><div class="c p">People</div>
</div>

<blockquote class="big">
"The death of a program happens when the programmer team possessing its theory is dissolved."
</blockquote>

<!--
The right-hand column is our bet. Nobody has measured it yet.
We used to get our mental model for free, by writing and reviewing the code. That side effect disappears, but the decisions in the last row stay with us.
Naur's "theory" is that mental model: knowing why the program is the way it is, and how it can change. He says documents alone cannot carry it. People get it by working together.
-->

---
tag: Why it matters
source: 'Kent Beck at QCon SF, <a href="https://www.infoq.com/news/2026/12/qcon-sf-kent-beck-features/">reported by Daniel Curtis, InfoQ</a> (2026). The shortcut is a mock-up made for this slide'
---

# Without that model, agents spend our options and we do not notice

<div class="split">
  <img src="/img/shortcut.png" alt="Container map with a thick green arrow from the voice service straight to the model file" />
  <div>
    <div class="card"><h3>Kent Beck on coding agents</h3>The genie "just doesn't seem to care about futures", all the things we could do next.</div>
    <div class="card on"><h3>The green arrow</h3>In the code: a few lines that work. On the map: voice now depends on the file format, so changing it got harder.</div>
  </div>
</div>

<!--
Beck: a system is worth its features plus its futures. He also calls that second part optionality.
The example is our own app. Today voice goes through the server and knows nothing about the file format. Do not claim more than that: voice has not changed since the first version, so our history does not prove the boundary helped.
Imagine an agent adds this direct write. The feature works, and nothing tells us an option is gone. On the map it is one arrow we can discuss.
-->

---
tag: The map
source: 'C4 model by Simon Brown, <a href="https://c4model.com">c4model.com</a>. Maps: SpeculOS drawn by SpeculOS'
---

# SpeculOS keeps one model and draws it at three C4 zoom levels

<p class="lead">The C4 model (Simon Brown) draws software like a map with four zoom levels: context, containers, components and code. Each level is for a different reader, from a sponsor to a developer.</p>

<div class="zoom">
  <figure><div class="im"><img src="/img/context.png" alt="System context map of SpeculOS" /></div><figcaption><b>Context</b><br/>Who uses it, what it depends on</figcaption></figure>
  <figure><div class="im"><img src="/img/containers.png" alt="Container map of SpeculOS" /></div><figcaption><b>Containers</b><br/>9 parts that run or are stored</figcaption></figure>
  <figure><div class="im"><img src="/img/components.png" alt="Component map of speculos-core" /></div><figcaption><b>Components</b><br/>11 modules inside the core</figcaption></figure>
</div>

<p class="foot">People change it by talking or clicking, agents through a CLI. The model is a text file in git, next to the code.</p>

<!--
C4 has four levels: context, containers, components, code. We draw the first three.
Every map is computed from the same model, so the levels cannot contradict each other.
Today the map is only as true as we keep it: nothing checks it against the code yet. That leads to the last slide.
This is the place for a short live demo: open the app, zoom from context to components.
-->

---
layout: vision
tag: The next two days
---

# What if the map becomes the source, and code is just its output?

<div class="bets">
  <div><VisionArt kind="regrow" /><div><h3>Delete the code, keep the map</h3><p>Software we can regrow at any time, in any language.</p><p class="try"><b>Try:</b> delete our voice service. Agents regrow it in Rust from the map and its tests.</p></div></div>
  <div><VisionArt kind="fork" /><div><h3>Build three futures, keep one</h3><p>We stop debating designs and walk through finished ones.</p><p class="try"><b>Try:</b> three agent teams build the same feature three ways overnight. We pick on the map.</p></div></div>
  <div><VisionArt kind="hundred" /><div><h3>Throw 100 futures at a design</h3><p>We see which options a decision closes before we take it.</p><p class="try"><b>Try:</b> agents invent 100 change requests and colour the map by how much each one hurts.</p></div></div>
  <div><VisionArt kind="talk" /><div><h3>Talk or sketch, see it built</h3><p>The conversation is the development environment.</p><p class="try"><b>Try:</b> one hour, no keyboards. We talk and draw boxes on an iPad, the map moves, and agents ship what we agreed.</p></div></div>
</div>

<!--
None of this exists yet, and all of it can fail. That is what the two days are for.
1. Delete the code: the voice service is about 700 lines of Python, small enough to try. First we write down its behaviour as tests. If the regrown version works, the map held everything that mattered. If not, we learn what the map is missing.
2. Three futures: building is cheap now, so we can compare real designs. We choose the one that keeps the most options open, and throw the other two away.
3. 100 futures: this is Beck's optionality made visible. The dots in the picture are an illustration. Check it on our own history: would it have predicted the changes that hurt?
4. Talk or sketch: voice already proposes map changes today. New: an iPad app where a box and arrow drawn with the Pencil, with a handwritten label, becomes an element and a relationship on the map. And agents building from the agreed map while we are still in the room.
Close by asking: which one do we want to see working tomorrow evening?
-->
