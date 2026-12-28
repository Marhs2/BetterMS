//! 수식 조각의 값을 구한다. 함수마다의 셈이 여기에 있다.

use super::*;

/// 지금 계산하는 칸. `arr`: 범위를 하나씩 풀어 셈한다(배열 수식).
#[derive(Clone, Copy)]
pub(super) struct Ctx<'a> {
    pub m: &'a Model,
    pub at: At,
    pub arr: bool,
}

fn num(n: f64) -> Res<Val> {
    if n.is_finite() { Ok(Val::One(V::N(n))) } else { er(NUM) }
}
fn text(t: impl Into<CompactString>) -> Res<Val> {
    let t = t.into();
    // 칸 하나에는 32,767자까지만 들어간다.
    if t.len() > 32_767 && t.encode_utf16().count() > 32_767 { er(VALUE) } else { Ok(Val::One(V::T(t))) }
}
fn truth(b: bool) -> Res<Val> {
    Ok(Val::One(V::B(b)))
}

/// 15자리로 다듬은 뒤 자릿수에 맞춰 줄인다. 2.675를 둘째 자리에서 올리면 엑셀처럼 2.68이 된다.
fn rounded(v: f64, n: f64, f: fn(f64) -> f64) -> f64 {
    let n = n.trunc().clamp(-308.0, 308.0) as i32;
    let p = 10f64.powi(n.abs());
    let x = f(clean(if n < 0 { v.abs() / p } else { v.abs() * p }));
    if !x.is_finite() {
        return v;
    }
    (if n < 0 { x * p } else { x / p }).copysign(v)
}

fn square(l: &[f64]) -> f64 {
    let mean = l.iter().sum::<f64>() / l.len() as f64;
    l.iter().map(|x| (x - mean).powi(2)).sum()
}

fn percentile(l: &mut [f64], k: f64) -> Res<Val> {
    if l.is_empty() || !(0.0..=1.0).contains(&k) {
        return er(NUM);
    }
    l.sort_by(f64::total_cmp);
    let x = k * (l.len() - 1) as f64;
    let i = x.floor() as usize;
    num(l[i] + (x - i as f64) * (l.get(i + 1).unwrap_or(&l[i]) - l[i]))
}

/// 다달이 같은 돈을 낼 때의 식: pv(1+r)^n + pmt(1+r·type)((1+r)^n−1)/r + fv = 0
fn future(r: f64, n: f64, pmt: f64, pv: f64, kind: f64) -> f64 {
    if r == 0.0 { -(pv + pmt * n) } else { let g = (1.0 + r).powf(n); -(pv * g + pmt * (1.0 + r * kind) * (g - 1.0) / r) }
}
fn payment(r: f64, n: f64, pv: f64, fv: f64, kind: f64) -> f64 {
    if r == 0.0 { -(pv + fv) / n } else { let g = (1.0 + r).powf(n); -(pv * g + fv) * r / ((1.0 + r * kind) * (g - 1.0)) }
}
/// 0이 되는 곳을 찾는다.
fn solve(mut x: f64, f: impl Fn(f64) -> f64) -> Res<Val> {
    for _ in 0..100 {
        let (y, h) = (f(x), 1e-6 * x.abs().max(1e-3));
        let next = x - y * 2.0 * h / (f(x + h) - f(x - h));
        if !next.is_finite() || next <= -1.0 {
            return er(NUM);
        }
        if (next - x).abs() < 1e-11 {
            return num(next);
        }
        x = next;
    }
    er(NUM)
}

impl Ctx<'_> {
    fn arrays(self) -> Self {
        Ctx { arr: true, ..self }
    }

    // ── 자리에서 값으로 ──

    fn cell(&self, at: At) -> Res<V> {
        if self.m.pending(at) { Err(Stop::Need(at)) } else { Ok(self.m.get(at).clone()) }
    }
    /// 자리 안의 빈 칸이 아닌 값을 열마다 위에서부터 본다. `f`가 거짓을 주면 멈춘다.
    fn each(&self, a: Area, f: &mut dyn FnMut(u32, u32, &V) -> Res<bool>) -> Res<()> {
        let [r0, c0, r1, c1] = a.1;
        let late = |(k, rows): (&(usize, u32), &BTreeSet<u32>)| (k.0 == a.0 && (c0..=c1).contains(&k.1)).then(|| rows.range(r0..=r1).next().map(|r| (k.0, *r, k.1))).flatten();
        if let Some(at) = self.m.pend.iter().find_map(late) {
            return Err(Stop::Need(at));
        }
        let Some(cols) = self.m.cells.get(a.0) else { return Ok(()) };
        for c in c0..=c1.min(cols.len().wrapping_sub(1) as u32) {
            let Some(col) = cols.get(c as usize) else { break };
            for (r, v) in col.range(r0..=r1).filter(|v| *v.1 != V::None) {
                if !f(*r, c, v)? {
                    return Ok(());
                }
            }
        }
        Ok(())
    }
    /// 자리의 값을 모두 펼친다. 열이나 행 전체는 자료가 있는 데까지만 본다.
    fn mat(&self, a: Area) -> Res<Mat> {
        let (rows, cols) = self.m.extent();
        let [r0, c0, mut r1, mut c1] = a.1;
        if r1 == ROWS - 1 {
            r1 = r1.min(rows - 1).max(r0);
        }
        if c1 == COLS - 1 {
            c1 = c1.min(cols - 1).max(c0);
        }
        let a = Area(a.0, [r0, c0, r1, c1]);
        if a.h() * a.w() > 1 << 22 {
            return cannot("한 번에 계산하기에는 범위가 너무 넓습니다.");
        }
        let mut m = Mat { h: a.h(), w: a.w(), v: vec![V::None; a.h() * a.w()] };
        self.each(a, &mut |r, c, v| {
            m.v[(r - r0) as usize * m.w + (c - c0) as usize] = v.clone();
            Ok(true)
        })?;
        Ok(m)
    }
    pub fn spread(&self, v: Val) -> Res<Mat> {
        match v {
            Val::One(v) => Ok(Mat { h: 1, w: 1, v: vec![v] }),
            Val::Arr(m) => Ok(m),
            Val::Ref(a) => self.mat(a),
        }
    }
    /// 값 하나로 줄인다. 범위는 같은 행이나 열의 칸을 쓴다. 오류 값도 값으로 돌려준다.
    fn narrow(&self, v: Val) -> Res<V> {
        match v {
            Val::One(v) => Ok(v),
            Val::Arr(m) => Ok(m.v.into_iter().next().unwrap_or(V::None)),
            Val::Ref(a) if a.one() || self.arr => self.cell(a.at(0, 0)),
            Val::Ref(a) => {
                let [r0, c0, r1, c1] = a.1;
                if c0 == c1 && (r0..=r1).contains(&self.at.1) {
                    self.cell((a.0, self.at.1, c0))
                } else if r0 == r1 && (c0..=c1).contains(&self.at.2) {
                    self.cell((a.0, r0, self.at.2))
                } else {
                    Ok(V::E(VALUE))
                }
            }
        }
    }

    pub fn one(&self, x: &Ex) -> Res<V> {
        self.narrow(self.val(x)?)
    }
    /// 오류 값도 값으로 받는다.
    fn soft(&self, x: &Ex) -> Res<V> {
        match self.one(x) {
            Err(Stop::Er(e)) => Ok(V::E(e)),
            r => r,
        }
    }
    fn n(&self, x: &Ex) -> Res<f64> {
        self.one(x)?.num()
    }
    fn s(&self, x: &Ex) -> Res<CompactString> {
        self.one(x)?.text()
    }
    /// i번째 인수의 수. 없거나 비었으면 `d`
    fn nth(&self, a: &[Ex], i: usize, d: f64) -> Res<f64> {
        match a.get(i) {
            None | Some(Ex::Gap) => Ok(d),
            Some(x) => self.n(x),
        }
    }
    fn area(&self, x: &Ex) -> Res<Area> {
        match self.val(x)? {
            Val::Ref(a) => Ok(a),
            Val::One(V::E(e)) => er(e),
            _ => er(VALUE),
        }
    }

    pub fn val(&self, x: &Ex) -> Res<Val> {
        Ok(match x {
            Ex::Lit(v) => Val::One(v.clone()),
            Ex::Gap => Val::One(V::None),
            Ex::Area(a) => Val::Ref(*a),
            Ex::Arr(m) => Val::Arr(m.clone()),
            Ex::Neg(a) => return self.map(self.val(a)?, |v| Ok(V::N(-v.num()?))),
            Ex::Pct(a) => return self.map(self.val(a)?, |v| Ok(V::N(clean(v.num()? / 100.0)))),
            Ex::Bin(op, a, b) => {
                let (a, b) = (self.val(a)?, self.val(b)?);
                let many = |v: &Val| match v {
                    Val::Arr(_) => true,
                    Val::Ref(a) => self.arr && !a.one(),
                    _ => false,
                };
                if !many(&a) && !many(&b) {
                    return Ok(Val::One(self.pair(*op, &self.narrow(a)?, &self.narrow(b)?)?));
                }
                let one = |v: Val| if many(&v) { self.spread(v) } else { Ok(Mat { h: 1, w: 1, v: vec![self.narrow(v)?] }) };
                let (a, b) = (one(a)?, one(b)?);
                let (h, w) = (a.h.max(b.h), a.w.max(b.w));
                let v = (0..h * w).map(|k| self.catch(self.pair(*op, &a.get(k / w, k % w), &b.get(k / w, k % w)))).collect::<Res<_>>()?;
                Val::Arr(Mat { h, w, v })
            }
            Ex::Span(a, b) => {
                let (a, b) = (self.area(a)?, self.area(b)?);
                if a.0 != b.0 {
                    return er(REF);
                }
                Val::Ref(join(a, b))
            }
            Ex::Not(why, _) => return Err(Stop::Cannot(why.clone())),
            Ex::Call(f, a) => return self.lift(f, a),
        })
    }
    /// 엑셀의 오류를 값으로 바꾼다.
    fn catch(&self, r: Res<V>) -> Res<V> {
        match r {
            Err(Stop::Er(e)) => Ok(V::E(e)),
            r => r,
        }
    }
    fn map(&self, v: Val, f: impl Fn(&V) -> Res<V>) -> Res<Val> {
        match v {
            Val::Ref(a) if self.arr && !a.one() => self.map(Val::Arr(self.mat(a)?), f),
            Val::Arr(m) => Ok(Val::Arr(Mat { v: m.v.iter().map(|v| self.catch(f(v))).collect::<Res<_>>()?, ..m })),
            v => Ok(Val::One(f(&self.narrow(v)?)?)),
        }
    }
    fn pair(&self, op: Op, a: &V, b: &V) -> Res<V> {
        if let V::E(e) = a {
            return er(e);
        }
        if let V::E(e) = b {
            return er(e);
        }
        if op == Op::Cat {
            let mut t = a.text()?;
            t.push_str(&b.text()?);
            return Ok(V::T(t));
        }
        if matches!(op, Op::Eq | Op::Ne | Op::Lt | Op::Gt | Op::Le | Op::Ge) {
            return Ok(V::B(holds(op, order(a, b))));
        }
        let (a, b) = (a.num()?, b.num()?);
        let sum = |a: f64, b: f64| if same(a, -b) { 0.0 } else { a + b };
        let n = match op {
            Op::Add => sum(a, b),
            Op::Sub => sum(a, -b),
            Op::Mul => a * b,
            Op::Div if b == 0.0 => return er(DIV),
            Op::Div => a / b,
            _ if a == 0.0 && b == 0.0 => return er(NUM),
            _ if a == 0.0 && b < 0.0 => return er(DIV),
            _ => a.powf(b),
        };
        if n.is_finite() { Ok(V::N(n)) } else { er(NUM) }
    }

    /// 값 하나를 받는 인수에 배열이 오면 하나씩 셈해 배열로 돌려준다.
    fn lift(&self, f: &'static Fun, a: &[Ex]) -> Res<Val> {
        let many: Vec<usize> = (0..a.len()).filter(|i| f.lifts(*i) && wide(&a[*i], self.arr)).collect();
        if many.is_empty() {
            return self.call(f.0, a);
        }
        let mats: Vec<Mat> = many.iter().map(|i| self.spread(self.val(&a[*i])?)).collect::<Res<_>>()?;
        let (h, w) = mats.iter().fold((1, 1), |m, x| (m.0.max(x.h), m.1.max(x.w)));
        let mut args = a.to_vec();
        let mut v = Vec::with_capacity(h * w);
        for k in 0..h * w {
            for (i, m) in many.iter().zip(&mats) {
                args[*i] = Ex::Lit(m.get(k / w, k % w));
            }
            v.push(self.catch(self.call(f.0, &args).and_then(|x| self.narrow(x)))?);
        }
        Ok(Val::Arr(Mat { h, w, v }))
    }

    // ── 여러 값을 모으기 ──

    /// 인수에 든 값을 모두 본다. 두 번째 값은 칸이 아니라 수식에 바로 적은 값인지다.
    fn all(&self, a: &[Ex], f: &mut dyn FnMut(&V, bool) -> Res<()>) -> Res<()> {
        for x in a {
            match self.val(x)? {
                Val::One(v) => f(&v, true)?,
                Val::Arr(m) => m.v.iter().try_for_each(|v| f(v, false))?,
                Val::Ref(r) => self.each(r, &mut |_, _, v| f(v, false).map(|_| true))?,
            }
        }
        Ok(())
    }
    /// SUM처럼 수만 모은다. 칸에 든 글자와 논리값은 건너뛴다.
    fn nums(&self, a: &[Ex]) -> Res<Vec<f64>> {
        let mut l = vec![];
        self.all(a, &mut |v, told| {
            match v {
                V::N(n) => l.push(*n),
                V::E(e) => return er(e),
                v if told => l.push(v.num()?),
                _ => {}
            }
            Ok(())
        })?;
        Ok(l)
    }

    /// 조건이 모두 맞는 자리의 값. `of`가 없으면 맞는 자리의 수만 센다.
    fn sift(&self, of: Option<Area>, tests: &[Ex]) -> Res<(Vec<V>, usize)> {
        let mut rules = vec![];
        for p in tests.chunks(2) {
            let a = self.area(&p[0])?;
            rules.push((a, Rule::new(&self.soft(&p[1])?)));
        }
        let first = rules[0].0;
        let shape = of.unwrap_or(first);
        if rules.iter().any(|r| (r.0.h(), r.0.w()) != (first.h(), first.w())) {
            return er(VALUE);
        }
        // SUMIF의 더할 범위는 첫 칸만 뜻이 있고 크기는 조건 범위를 따른다.
        let end = |r: u32, n: usize, most: u32| (r + n as u32 - 1).min(most - 1);
        let shape = Area(shape.0, [shape.1[0], shape.1[1], end(shape.1[0], first.h(), ROWS), end(shape.1[1], first.w(), COLS)]);
        // 빈 칸은 저장되어 있지 않으므로, 빈 칸이 맞지 않는 조건의 범위를 훑는다. 모두 맞으면 더할 범위를 훑는다.
        let lead = rules.iter().position(|r| !r.1.fits(&V::None));
        let base = lead.map_or(shape, |i| rules[i].0);
        let (mut l, mut n) = (vec![], 0);
        let check = |i: u32, j: u32, v: &V| -> Res<bool> {
            for (k, (a, rule)) in rules.iter().enumerate() {
                let fits = if Some(k) == lead { rule.fits(v) } else { rule.fits(&self.cell((a.0, a.1[0] + i, a.1[1] + j))?) };
                if !fits {
                    return Ok(false);
                }
            }
            Ok(true)
        };
        if lead.is_none() && of.is_none() {
            // 빈 칸까지 센다. 자료가 있는 데까지만 보고 나머지는 모두 빈 칸이다.
            let (rows, cols) = self.m.extent();
            let (h, w) = (first.h().min(rows as usize), first.w().min(cols as usize));
            for k in 0..h * w {
                n += check((k / w) as u32, (k % w) as u32, &V::None)? as usize;
            }
            return Ok((l, n + first.h() * first.w() - h * w));
        }
        let of = of.map(|_| shape);
        self.each(base, &mut |r, c, v| {
            let (i, j) = (r - base.1[0], c - base.1[1]);
            if check(i, j, v)? {
                n += 1;
                if let Some(o) = of {
                    l.push(if lead.is_none() { v.clone() } else { self.cell((o.0, o.1[0] + i, o.1[1] + j))? });
                }
            }
            Ok(true)
        })?;
        Ok((l, n))
    }
    fn picked(&self, of: Area, tests: &[Ex]) -> Res<Vec<f64>> {
        self.sift(Some(of), tests)?.0.into_iter().filter_map(|v| match v {
            V::N(n) => Some(Ok(n)),
            V::E(e) => Some(er(e)),
            _ => None,
        }).collect()
    }

    // ── 찾기 ──

    /// 한 줄에서 찾은 자리. `mode`: 0 같은 것, -1 같거나 작은 것 가운데 가장 큰 것, 1 같거나 큰 것 가운데 가장 작은 것
    fn seek(&self, key: &V, line: &Val, mode: i32, wilds: bool, back: bool) -> Res<Option<usize>> {
        if let V::E(e) = key {
            return er(e);
        }
        let hit = finder(key, wilds);
        let mut best: Option<(usize, V)> = None;
        let mut exact = None;
        let kind = |v: &V| std::mem::discriminant(v);
        let key_kind = if *key == V::None { kind(&V::N(0.0)) } else { kind(key) };
        let mut look = |i: usize, v: &V| {
            if hit(v) {
                exact = Some(i);
                return back;
            }
            if mode != 0 && kind(v) == key_kind {
                let good = order(v, key) == if mode < 0 { Ordering::Less } else { Ordering::Greater };
                let better = best.as_ref().is_none_or(|(_, b)| order(v, b) == if mode < 0 { Ordering::Greater } else { Ordering::Less } || back && order(v, b) == Ordering::Equal);
                if good && better {
                    best = Some((i, v.clone()));
                }
            }
            true
        };
        match line {
            Val::Ref(a) => {
                let tall = a.w() == 1;
                self.each(*a, &mut |r, c, v| Ok(look(if tall { r - a.1[0] } else { c - a.1[1] } as usize, v)))?
            }
            Val::Arr(m) => {
                for (i, v) in m.v.iter().enumerate() {
                    if !look(i, v) {
                        break;
                    }
                }
            }
            Val::One(v) => {
                look(0, v);
            }
        }
        Ok(exact.or(best.map(|b| b.0)))
    }
    /// 차례로 놓인 줄에서 `key`보다 크지 않은(`down`이면 작지 않은) 마지막 자리
    fn sorted(&self, key: &V, line: &Val, down: bool) -> Res<Option<usize>> {
        if let V::E(e) = key {
            return er(e);
        }
        let zero = V::N(0.0);
        let key = if *key == V::None { &zero } else { key };
        let (mut last, kind) = (None, std::mem::discriminant(key));
        let mut look = |i: usize, v: &V| {
            if std::mem::discriminant(v) == kind {
                if order(v, key) == if down { Ordering::Less } else { Ordering::Greater } {
                    return false;
                }
                last = Some(i);
            }
            true
        };
        match line {
            Val::Ref(a) => {
                let tall = a.w() == 1;
                self.each(*a, &mut |r, c, v| Ok(look(if tall { r - a.1[0] } else { c - a.1[1] } as usize, v)))?
            }
            Val::Arr(m) => {
                m.v.iter().enumerate().all(|(i, v)| look(i, v));
            }
            Val::One(v) => {
                look(0, v);
            }
        }
        Ok(last)
    }
    fn size(&self, v: &Val) -> (usize, usize) {
        match v {
            Val::One(_) => (1, 1),
            Val::Ref(a) => (a.h(), a.w()),
            Val::Arr(m) => (m.h, m.w),
        }
    }
    /// 값에서 (i, j)부터 h×w만큼
    fn part(&self, v: &Val, i: usize, j: usize, h: usize, w: usize) -> Res<Val> {
        let (rows, cols) = self.size(v);
        if i + h > rows || j + w > cols {
            return er(REF);
        }
        Ok(match v {
            Val::One(v) => Val::One(v.clone()),
            Val::Ref(a) => Val::Ref(Area(a.0, [a.1[0] + i as u32, a.1[1] + j as u32, a.1[0] + (i + h - 1) as u32, a.1[1] + (j + w - 1) as u32])),
            Val::Arr(m) => Val::Arr(Mat { h, w, v: (0..h * w).map(|k| m.get(i + k / w, j + k % w)).collect() }),
        })
    }

    fn date(&self, x: &Ex) -> Res<(i64, i64, i64)> {
        let n = self.n(x)?;
        if !(0.0..2_958_466.0).contains(&n) {
            return er(NUM);
        }
        let (y, m, d) = numfmt::civil(n as i64, self.m.date1904);
        Ok((y, m as i64, d as i64))
    }
    fn serial(&self, y: i64, m: i64, d: i64) -> Res<Val> {
        let n = serial(y, m, d, self.m.date1904);
        if (0.0..2_958_466.0).contains(&n) { num(n) } else { er(NUM) }
    }
    /// 하루를 86,400초로 센 시각. 두 번째는 쓴 자리의 요일(일요일 0)
    fn clock(&self, x: &Ex) -> Res<i64> {
        let n = self.n(x)?;
        if n < 0.0 { er(NUM) } else { Ok((n.fract() * 86_400.0).round() as i64 % 86_400) }
    }
    fn weekday(&self, n: i64) -> i64 {
        (n + if self.m.date1904 { 1462 } else { 0 } + 6).rem_euclid(7)
    }
    fn holidays(&self, a: Option<&Ex>) -> Res<HashSet<i64>> {
        Ok(match a {
            None | Some(Ex::Gap) => HashSet::new(),
            Some(x) => self.nums(std::slice::from_ref(x))?.into_iter().map(|n| n as i64).collect(),
        })
    }

    /// 글을 글자 단위로 나눈다. 엑셀은 UTF-16으로 세지만 한글과 영문은 같다.
    fn chars(&self, x: &Ex) -> Res<Vec<char>> {
        Ok(self.s(x)?.chars().collect())
    }
    fn count(&self, a: &[Ex], i: usize, d: f64) -> Res<usize> {
        let n = self.nth(a, i, d)?;
        if n < 0.0 { er(VALUE) } else { Ok(n as usize) }
    }

    fn call(&self, name: &str, a: &[Ex]) -> Res<Val> {
        // 수 하나를 받아 수 하나를 돌려주는 함수
        let math = |f: fn(f64) -> f64| num(f(self.n(&a[0])?));
        let is = |f: fn(&V) -> bool| truth(f(&self.soft(&a[0])?));
        match name {
            // ── 수학 ──
            "SUM" => {
                // 수백만 칸을 모으지 않고 바로 더한다. 자릿수가 다른 수를 더할 때의 오차도 줄인다.
                let (mut s, mut e) = (0.0f64, 0.0);
                self.all(a, &mut |v, told| {
                    let n = match v {
                        V::N(n) => *n,
                        V::E(e) => return er(e),
                        v if told => v.num()?,
                        _ => return Ok(()),
                    };
                    let t = s + n;
                    e += if s.abs() >= n.abs() { (s - t) + n } else { (n - t) + s };
                    s = t;
                    Ok(())
                })?;
                num(if (s + e).is_finite() { s + e } else { s })
            }
            "PRODUCT" => {
                let l = self.nums(a)?;
                num(if l.is_empty() { 0.0 } else { l.iter().product() })
            }
            "SUMSQ" => num(self.nums(a)?.iter().map(|n| n * n).sum()),
            "SUMIF" | "AVERAGEIF" => {
                let of = match a.get(2) {
                    None | Some(Ex::Gap) => self.area(&a[0])?,
                    Some(x) => self.area(x)?,
                };
                let l = self.picked(of, &a[..2])?;
                let s: f64 = l.iter().sum();
                if name == "SUMIF" { num(s) } else if l.is_empty() { er(DIV) } else { num(s / l.len() as f64) }
            }
            "SUMIFS" | "AVERAGEIFS" | "MAXIFS" | "MINIFS" | "COUNTIFS" | "COUNTIF" => {
                let from = (!name.starts_with("COUNT")) as usize;
                if (a.len() - from) % 2 == 1 {
                    return er(VALUE);
                }
                if from == 0 {
                    return num(self.sift(None, a)?.1 as f64);
                }
                let l = self.picked(self.area(&a[0])?, &a[1..])?;
                let s: f64 = l.iter().sum();
                match name {
                    "SUMIFS" => num(s),
                    "AVERAGEIFS" => if l.is_empty() { er(DIV) } else { num(s / l.len() as f64) },
                    _ if l.is_empty() => num(0.0),
                    "MAXIFS" => num(l.into_iter().fold(f64::MIN, f64::max)),
                    _ => num(l.into_iter().fold(f64::MAX, f64::min)),
                }
            }
            "SUMPRODUCT" => {
                let l: Vec<Mat> = a.iter().map(|x| self.arrays().val(x).and_then(|v| self.spread(v))).collect::<Res<_>>()?;
                if l.iter().any(|m| (m.h, m.w) != (l[0].h, l[0].w)) {
                    return er(VALUE);
                }
                let mut s = 0.0;
                for i in 0..l[0].v.len() {
                    let mut p = 1.0;
                    for m in &l {
                        p *= match &m.v[i] {
                            V::N(n) => *n,
                            V::E(e) => return er(e),
                            _ => 0.0,
                        };
                    }
                    s += p;
                }
                num(s)
            }
            "SUBTOTAL" => {
                let k = self.n(&a[0])? as i32;
                let f = ["AVERAGE", "COUNT", "COUNTA", "MAX", "MIN", "PRODUCT", "STDEV", "STDEVP", "SUM", "VAR", "VARP"].get((k % 100 - 1) as usize).ok_or(Stop::Er(VALUE))?;
                let mut l = vec![];
                for x in &a[1..] {
                    let area = self.area(x)?;
                    let (hidden, sifted) = self.m.hidden.get(area.0).map_or((None, false), |h| (Some(&h.0), h.1));
                    self.each(area, &mut |r, c, v| {
                        let gone = (k > 100 || sifted) && hidden.is_some_and(|h| h.contains(&r));
                        // 안에 든 다른 소계는 두 번 더하지 않는다.
                        if !gone && !self.m.formula((area.0, r, c)).is_some_and(|f| f.contains("SUBTOTAL(")) {
                            l.push(v.clone());
                        }
                        Ok(true)
                    })?;
                }
                self.call(f, &[Ex::Arr(Mat { h: l.len(), w: 1, v: l })])
            }
            "ABS" => math(f64::abs),
            "INT" => math(|n| { let c = clean(n); c.floor() }),
            "SQRT" => math(f64::sqrt),
            "EXP" => math(f64::exp),
            "LN" => math(|n| if n > 0.0 { n.ln() } else { f64::NAN }),
            "LOG10" => math(|n| if n > 0.0 { n.log10() } else { f64::NAN }),
            "LOG" => {
                let (n, b) = (self.n(&a[0])?, self.nth(a, 1, 10.0)?);
                if n <= 0.0 || b <= 0.0 { er(NUM) } else if b == 1.0 { er(DIV) } else if b == 10.0 { num(n.log10()) } else { num(n.ln() / b.ln()) }
            }
            "PI" => num(std::f64::consts::PI),
            "SIGN" => math(|n| if n == 0.0 { 0.0 } else { n.signum() }),
            "SIN" => math(f64::sin),
            "COS" => math(f64::cos),
            "TAN" => math(f64::tan),
            "ASIN" => math(f64::asin),
            "ACOS" => math(f64::acos),
            "ATAN" => math(f64::atan),
            "ATAN2" => {
                let (x, y) = (self.n(&a[0])?, self.n(&a[1])?);
                if x == 0.0 && y == 0.0 { er(DIV) } else { num(y.atan2(x)) }
            }
            "RADIANS" => math(f64::to_radians),
            "DEGREES" => math(f64::to_degrees),
            "EVEN" => math(|n| (n.abs() / 2.0).ceil() * 2.0 * if n < 0.0 { -1.0 } else { 1.0 }),
            "ODD" => math(|n| (((n.abs() + 1.0) / 2.0).ceil() * 2.0 - 1.0) * if n < 0.0 { -1.0 } else { 1.0 }),
            "ROUND" => num(rounded(self.n(&a[0])?, self.n(&a[1])?, |x| (x + 0.5).floor())),
            "ROUNDUP" => num(rounded(self.n(&a[0])?, self.n(&a[1])?, f64::ceil)),
            "ROUNDDOWN" | "TRUNC" => num(rounded(self.n(&a[0])?, self.nth(a, 1, 0.0)?, f64::floor)),
            "MROUND" => {
                let (n, m) = (self.n(&a[0])?, self.n(&a[1])?);
                if m == 0.0 { num(0.0) } else if n * m < 0.0 { er(NUM) } else { num(clean((clean(n / m) + 0.5).floor() * m)) }
            }
            "CEILING" | "FLOOR" => {
                let (n, m) = (self.n(&a[0])?, self.n(&a[1])?);
                let up = name == "CEILING";
                if n == 0.0 || m == 0.0 { return if m == 0.0 && !up && n != 0.0 { er(DIV) } else { num(0.0) } }
                if n > 0.0 && m < 0.0 { return er(NUM) }
                let q = clean(n / m);
                // 둘 다 음수면 0에서 먼 쪽이 올림이다.
                num(clean(if up { q.ceil() } else { q.floor() } * m))
            }
            "CEILING.MATH" | "FLOOR.MATH" => {
                let n = self.n(&a[0])?;
                let (m, away) = (self.nth(a, 1, 1.0)?.abs(), self.nth(a, 2, 0.0)? != 0.0);
                if m == 0.0 { return num(0.0) }
                let q = clean(n / m);
                let up = (name == "CEILING.MATH") != (n < 0.0 && away);
                num(clean(if up { q.ceil() } else { q.floor() } * m))
            }
            "MOD" => {
                let (n, d) = (self.n(&a[0])?, self.n(&a[1])?);
                if d == 0.0 { return er(DIV) }
                let q = n / d;
                let r = n - d * if same(q, q.round()) { q.round() } else { q.floor() };
                num(if r.abs() < d.abs() * 1e-13 { 0.0 } else { r })
            }
            "QUOTIENT" => {
                let (n, d) = (self.n(&a[0])?, self.n(&a[1])?);
                if d == 0.0 { er(DIV) } else { num(clean(n / d).trunc()) }
            }
            "POWER" => Ok(Val::One(self.pair(Op::Pow, &self.one(&a[0])?, &self.one(&a[1])?)?)),
            "RAND" => num(self.m.random()),
            "RANDBETWEEN" => {
                let (lo, hi) = (self.n(&a[0])?.ceil(), self.n(&a[1])?.floor());
                if lo > hi { er(NUM) } else { num(lo + (self.m.random() * (hi - lo + 1.0)).floor()) }
            }
            "FACT" => {
                let n = self.n(&a[0])?.trunc();
                if !(0.0..=170.0).contains(&n) { er(NUM) } else { num((1..=n as u32).map(f64::from).product()) }
            }
            "COMBIN" => {
                let (n, k) = (self.n(&a[0])?.trunc(), self.n(&a[1])?.trunc());
                if k < 0.0 || n < k { return er(NUM) }
                let k = k.min(n - k);
                if k > 100_000.0 { return er(NUM) }
                num((1..=k as u32).fold(1.0, |p, i| p * (n - k + i as f64) / i as f64).round())
            }
            "GCD" | "LCM" => {
                let l = self.nums(a)?;
                if l.iter().any(|n| *n < 0.0 || *n >= 9e15) { return er(NUM) }
                let gcd = |mut a: u64, mut b: u64| { while b > 0 { (a, b) = (b, a % b) } a };
                let mut it = l.iter().map(|n| *n as u64);
                let first = it.next().unwrap_or(0);
                num(if name == "GCD" { it.fold(first, gcd) as f64 } else { it.fold(first as f64, |a, b| if a == 0.0 || b == 0 { 0.0 } else { a / gcd(a as u64, b) as f64 * b as f64 }) })
            }

            // ── 통계 ──
            "AVERAGE" => {
                let l = self.nums(a)?;
                if l.is_empty() { er(DIV) } else { num(l.iter().sum::<f64>() / l.len() as f64) }
            }
            "AVERAGEA" => {
                let (mut s, mut n) = (0.0, 0);
                self.all(a, &mut |v, told| {
                    if *v == V::None && !told { return Ok(()) }
                    s += if matches!(v, V::T(_)) && !told { 0.0 } else { v.num()? };
                    n += 1;
                    Ok(())
                })?;
                if n == 0 { er(DIV) } else { num(s / n as f64) }
            }
            "COUNT" => {
                let mut n = 0;
                let mut add = |v: &V, told: bool| { n += (matches!(v, V::N(_)) || told && !matches!(v, V::E(_)) && v.num().is_ok()) as usize; Ok(()) };
                for x in a {
                    match self.all(std::slice::from_ref(x), &mut add) { Err(Stop::Er(_)) => {} r => r? }
                }
                num(n as f64)
            }
            "COUNTA" => {
                let mut n = 0;
                for x in a {
                    match self.all(std::slice::from_ref(x), &mut |v, told| { n += (told || *v != V::None) as usize; Ok(()) }) { Err(Stop::Er(_)) => n += 1, r => r? }
                }
                num(n as f64)
            }
            "COUNTBLANK" => {
                let r = self.area(&a[0])?;
                let mut full = 0;
                self.each(r, &mut |_, _, v| { full += !matches!(v, V::T(t) if t.is_empty()) as usize; Ok(true) })?;
                num((r.h() * r.w() - full) as f64)
            }
            "MAX" => num(self.nums(a)?.into_iter().reduce(f64::max).unwrap_or(0.0)),
            "MIN" => num(self.nums(a)?.into_iter().reduce(f64::min).unwrap_or(0.0)),
            "MEDIAN" => percentile(&mut self.nums(a)?, 0.5),
            "PERCENTILE" | "PERCENTILE.INC" => percentile(&mut self.nums(&a[..1])?, self.n(&a[1])?),
            "QUARTILE" | "QUARTILE.INC" => percentile(&mut self.nums(&a[..1])?, self.n(&a[1])?.trunc() / 4.0),
            "MODE" | "MODE.SNGL" => {
                let l = self.nums(a)?;
                let mut seen: HashMap<u64, usize> = HashMap::new();
                l.iter().for_each(|n| *seen.entry(n.to_bits()).or_default() += 1);
                let most = seen.values().max().copied().unwrap_or(0);
                if most < 2 { er(NA) } else { num(*l.iter().find(|n| seen[&n.to_bits()] == most).unwrap()) }
            }
            "LARGE" | "SMALL" => {
                let (mut l, k) = (self.nums(&a[..1])?, self.n(&a[1])?.ceil());
                if k < 1.0 || k > l.len() as f64 { return er(NUM) }
                l.sort_by(f64::total_cmp);
                num(if name == "SMALL" { l[k as usize - 1] } else { l[l.len() - k as usize] })
            }
            "RANK" | "RANK.EQ" | "RANK.AVG" => {
                let (n, l, up) = (self.n(&a[0])?, self.nums(&a[1..2])?, self.nth(a, 2, 0.0)? != 0.0);
                let ties = l.iter().filter(|x| **x == n).count();
                if ties == 0 { return er(NA) }
                let r = l.iter().filter(|x| if up { **x < n } else { **x > n }).count() as f64 + 1.0;
                num(if name == "RANK.AVG" { r + (ties - 1) as f64 / 2.0 } else { r })
            }
            "STDEV" | "STDEV.S" | "VAR" | "VAR.S" | "STDEVP" | "STDEV.P" | "VARP" | "VAR.P" => {
                let l = self.nums(a)?;
                let n = l.len() as f64 - !name.ends_with('P') as u8 as f64;
                if n <= 0.0 { return er(DIV) }
                let v = square(&l) / n;
                num(if name.starts_with('S') { v.sqrt() } else { v })
            }
            "CORREL" => {
                let (x, y) = (self.spread(self.val(&a[0])?)?, self.spread(self.val(&a[1])?)?);
                if x.v.len() != y.v.len() { return er(NA) }
                let (x, y): (Vec<f64>, Vec<f64>) = x.v.iter().zip(&y.v).filter_map(|p| match p { (V::N(a), V::N(b)) => Some((*a, *b)), _ => None }).unzip();
                let n = x.len() as f64;
                let (mx, my) = (x.iter().sum::<f64>() / n, y.iter().sum::<f64>() / n);
                let d = (square(&x) * square(&y)).sqrt();
                if !(d > 0.0) { er(DIV) } else { num(x.iter().zip(&y).map(|(a, b)| (a - mx) * (b - my)).sum::<f64>() / d) }
            }

            // ── 논리 ──
            "IF" => {
                if self.one(&a[0])?.truth()? {
                    a.get(1).map_or(truth(true), |x| self.val(x))
                } else {
                    a.get(2).map_or(truth(false), |x| self.val(x))
                }
            }
            "IFS" => {
                for p in a.chunks(2) {
                    if self.one(&p[0])?.truth()? {
                        return p.get(1).map_or(er(VALUE), |x| self.val(x));
                    }
                }
                er(NA)
            }
            "IFERROR" | "IFNA" => match self.soft(&a[0])? {
                V::E(e) if name == "IFERROR" || e == NA => self.val(&a[1]),
                v => Ok(Val::One(if v == V::None { V::N(0.0) } else { v }.ok()?)),
            },
            "AND" | "OR" | "XOR" => {
                let (mut yes, mut n) = (0, 0);
                self.all(a, &mut |v, told| {
                    if !told && matches!(v, V::T(_) | V::None) { return Ok(()) }
                    yes += v.truth()? as usize;
                    n += 1;
                    Ok(())
                })?;
                if n == 0 { er(VALUE) } else { truth(match name { "AND" => yes == n, "OR" => yes > 0, _ => yes % 2 == 1 }) }
            }
            "NOT" => truth(!self.one(&a[0])?.truth()?),
            "TRUE" => truth(true),
            "FALSE" => truth(false),
            "SWITCH" => {
                let key = self.one(&a[0])?.ok()?;
                for p in a[1..].chunks(2) {
                    if p.len() == 1 { return self.val(&p[0]) }
                    if order(&key, &self.one(&p[0])?.ok()?) == Ordering::Equal { return self.val(&p[1]) }
                }
                er(NA)
            }
            "CHOOSE" => {
                let k = self.n(&a[0])?;
                if k < 1.0 { return er(VALUE) }
                a.get(k as usize).map_or(er(VALUE), |x| self.val(x))
            }

            // ── 찾기 ──
            "VLOOKUP" | "HLOOKUP" => {
                let (key, t) = (self.one(&a[0])?, self.val(&a[1])?);
                let (k, near) = (self.n(&a[2])?, match a.get(3) { None => true, Some(Ex::Gap) => false, Some(x) => self.one(x)?.truth()? });
                let ((h, w), v) = (self.size(&t), name == "VLOOKUP");
                if k < 1.0 { return er(VALUE) }
                let k = k as usize - 1;
                if k >= if v { w } else { h } { return er(REF) }
                let line = if v { self.part(&t, 0, 0, h, 1)? } else { self.part(&t, 0, 0, 1, w)? };
                let i = if near { self.sorted(&key, &line, false)? } else { self.seek(&key, &line, 0, true, false)? }.ok_or(Stop::Er(NA))?;
                if v { self.part(&t, i, k, 1, 1) } else { self.part(&t, k, i, 1, 1) }
            }
            "MATCH" => {
                let (key, line, mode) = (self.one(&a[0])?, self.val(&a[1])?, self.nth(a, 2, 1.0)?);
                let (h, w) = self.size(&line);
                if h > 1 && w > 1 { return er(NA) }
                let i = if mode == 0.0 { self.seek(&key, &line, 0, true, false)? } else { self.sorted(&key, &line, mode < 0.0)? };
                i.map_or(er(NA), |i| num(i as f64 + 1.0))
            }
            "XMATCH" => {
                let (key, line, mode, dir) = (self.one(&a[0])?, self.val(&a[1])?, self.nth(a, 2, 0.0)?, self.nth(a, 3, 1.0)?);
                self.seek(&key, &line, if mode == 2.0 { 0 } else { mode as i32 }, mode == 2.0, dir == -1.0)?.map_or(er(NA), |i| num(i as f64 + 1.0))
            }
            "XLOOKUP" => {
                let (key, line, out) = (self.one(&a[0])?, self.val(&a[1])?, self.val(&a[2])?);
                let (mode, dir) = (self.nth(a, 4, 0.0)?, self.nth(a, 5, 1.0)?);
                let ((h, w), (oh, ow)) = (self.size(&line), self.size(&out));
                if h > 1 && w > 1 || if w == 1 { oh != h } else { ow != w } { return er(VALUE) }
                match self.seek(&key, &line, if mode == 2.0 { 0 } else { mode as i32 }, mode == 2.0, dir == -1.0)? {
                    Some(i) => if w == 1 { self.part(&out, i, 0, 1, ow) } else { self.part(&out, 0, i, oh, 1) },
                    None => match a.get(3) { None | Some(Ex::Gap) => er(NA), Some(x) => self.val(x) },
                }
            }
            "LOOKUP" => {
                let (key, t) = (self.one(&a[0])?, self.arrays().val(&a[1])?);
                let (h, w) = self.size(&t);
                let line = if h >= w { self.part(&t, 0, 0, h, 1)? } else { self.part(&t, 0, 0, 1, w)? };
                let i = self.sorted(&key, &line, false)?.ok_or(Stop::Er(NA))?;
                let out = match a.get(2) {
                    Some(x) => self.arrays().val(x)?,
                    None => if h >= w { self.part(&t, 0, w - 1, h, 1)? } else { self.part(&t, h - 1, 0, 1, w)? },
                };
                if self.size(&out).1 == 1 { self.part(&out, i, 0, 1, 1) } else { self.part(&out, 0, i, 1, 1) }
            }
            "INDEX" => {
                let t = self.val(&a[0])?;
                let (h, w) = self.size(&t);
                let (mut r, mut c) = (self.nth(a, 1, 0.0)?, self.nth(a, 2, 0.0)?);
                // 한 줄에서는 몇 번째인지만 적는다.
                if a.len() == 2 && h == 1 && w > 1 { (r, c) = (1.0, r) }
                if r < 0.0 || c < 0.0 { return er(VALUE) }
                let (r, c) = (r as usize, c as usize);
                self.part(&t, r.saturating_sub(1), c.saturating_sub(1), if r == 0 { h } else { 1 }, if c == 0 { w } else { 1 })
            }
            "OFFSET" => {
                let b = self.area(&a[0])?;
                let n = |i: usize, d: usize| self.nth(a, i, d as f64).map(|n| n as i64);
                let (r, c, h, w) = (b.1[0] as i64 + n(1, 0)?, b.1[1] as i64 + n(2, 0)?, n(3, b.h())?, n(4, b.w())?);
                if h == 0 || w == 0 { return er(REF) }
                let (r, h) = if h < 0 { (r + h + 1, -h) } else { (r, h) };
                let (c, w) = if w < 0 { (c + w + 1, -w) } else { (c, w) };
                if r < 0 || c < 0 || r + h > ROWS as i64 || c + w > COLS as i64 { return er(REF) }
                Ok(Val::Ref(Area(b.0, [r as u32, c as u32, (r + h - 1) as u32, (c + w - 1) as u32])))
            }
            "INDIRECT" => {
                if self.nth(a, 1, 1.0)? == 0.0 { return cannot("R1C1 꼴의 INDIRECT는 계산할 수 없습니다.") }
                match self.m.parse(&self.s(&a[0])?, self.at) {
                    Ok(Ex::Area(a)) => Ok(Val::Ref(a)),
                    _ => er(REF),
                }
            }
            "ROW" | "COLUMN" => {
                let v = name == "ROW";
                let r = match a.first() { None | Some(Ex::Gap) => Area(self.at.0, [self.at.1, self.at.2, self.at.1, self.at.2]), Some(x) => self.area(x)? };
                if !self.arr { return num((if v { r.1[0] } else { r.1[1] }) as f64 + 1.0) }
                let n = if v { r.h().min(self.m.extent().0.max(1000) as usize) } else { r.w() };
                let l = (0..n).map(|i| V::N(if v { r.1[0] } else { r.1[1] } as f64 + i as f64 + 1.0)).collect();
                Ok(if n == 1 { Val::One(V::N(if v { r.1[0] } else { r.1[1] } as f64 + 1.0)) } else { Val::Arr(if v { Mat { h: n, w: 1, v: l } } else { Mat { h: 1, w: n, v: l } }) })
            }
            "ROWS" => num(self.size(&self.val(&a[0])?).0 as f64),
            "COLUMNS" => num(self.size(&self.val(&a[0])?).1 as f64),
            "TRANSPOSE" => {
                let m = self.spread(self.val(&a[0])?)?;
                Ok(Val::Arr(Mat { h: m.w, w: m.h, v: (0..m.v.len()).map(|k| m.get(k % m.h, k / m.h)).collect() }))
            }
            "ADDRESS" => {
                let (r, c, k) = (self.n(&a[0])?, self.n(&a[1])?, self.nth(a, 2, 1.0)?);
                if self.nth(a, 3, 1.0)? == 0.0 { return cannot("R1C1 꼴의 ADDRESS는 계산할 수 없습니다.") }
                if !(1.0..=ROWS as f64).contains(&r) || !(1.0..=COLS as f64).contains(&c) { return er(VALUE) }
                let (cd, rd) = (if k == 1.0 || k == 3.0 { "$" } else { "" }, if k == 1.0 || k == 2.0 { "$" } else { "" });
                let name = match a.get(4) { None | Some(Ex::Gap) => String::new(), Some(x) => { let s = self.s(x)?; if s.chars().all(|c| c.is_alphanumeric() || c == '_') && !s.starts_with(|c: char| c.is_ascii_digit()) { format!("{s}!") } else { format!("'{}'!", s.replace('\'', "''")) } } };
                text(format!("{name}{cd}{}{rd}{}", crate::xlsx::col_name(c as u32 - 1), r as u32))
            }
            "HYPERLINK" => self.val(a.last().unwrap()),
            "SINGLE" => Ok(Val::One(Ctx { arr: false, ..*self }.one(&a[0])?)),

            // ── 글자 ──
            "LEFT" => { let n = self.count(a, 1, 1.0)?; text(self.s(&a[0])?.chars().take(n).collect::<CompactString>()) }
            "RIGHT" => { let (c, n) = (self.chars(&a[0])?, self.count(a, 1, 1.0)?); text(c[c.len().saturating_sub(n)..].iter().collect::<CompactString>()) }
            "MID" => {
                let (from, n) = (self.n(&a[1])?, self.count(a, 2, 0.0)?);
                if from < 1.0 { er(VALUE) } else { text(self.s(&a[0])?.chars().skip(from as usize - 1).take(n).collect::<CompactString>()) }
            }
            "LEN" => num(self.s(&a[0])?.encode_utf16().count() as f64),
            "FIND" | "SEARCH" => {
                let (mut p, mut s, from) = (self.chars(&a[0])?, self.chars(&a[1])?, self.nth(a, 2, 1.0)?);
                if from < 1.0 || from as usize > s.len() + 1 { return er(VALUE) }
                let from = from as usize - 1;
                if name == "FIND" {
                    if p.is_empty() { return num(from as f64 + 1.0) }
                    return s[from..].windows(p.len()).position(|w| w == p).map_or(er(VALUE), |i| num((from + i) as f64 + 1.0));
                }
                let low = |l: &[char]| l.iter().map(|c| c.to_lowercase().next().unwrap_or(*c)).collect::<Vec<_>>();
                (p, s) = (low(&p), low(&s));
                p.truncate(255);
                p.push('*');
                (from..=s.len()).find(|i| wild(&p, &s[*i..])).map_or(er(VALUE), |i| num(i as f64 + 1.0))
            }
            "SUBSTITUTE" => {
                let (s, old, new) = (self.s(&a[0])?, self.s(&a[1])?, self.s(&a[2])?);
                if old.is_empty() { return text(s) }
                match a.get(3) {
                    None | Some(Ex::Gap) => text(s.replace(&*old, &new)),
                    Some(x) => {
                        let k = self.n(x)?;
                        if k < 1.0 { return er(VALUE) }
                        match s.match_indices(&*old).nth(k as usize - 1) { Some((i, _)) => text([&s[..i], &new, &s[i + old.len()..]].concat()), None => text(s) }
                    }
                }
            }
            "REPLACE" => {
                let (c, from, n, new) = (self.chars(&a[0])?, self.n(&a[1])?, self.count(a, 2, 0.0)?, self.s(&a[3])?);
                if from < 1.0 { return er(VALUE) }
                let i = (from as usize - 1).min(c.len());
                text(c[..i].iter().collect::<String>() + &new + &c[(i + n).min(c.len())..].iter().collect::<String>())
            }
            "TRIM" => text(self.s(&a[0])?.split(' ').filter(|w| !w.is_empty()).collect::<Vec<_>>().join(" ")),
            "CLEAN" => text(self.s(&a[0])?.chars().filter(|c| *c >= ' ').collect::<CompactString>()),
            "UPPER" => text(self.s(&a[0])?.to_uppercase()),
            "LOWER" => text(self.s(&a[0])?.to_lowercase()),
            "PROPER" => {
                let (mut o, mut on) = (String::new(), false);
                for c in self.s(&a[0])?.chars() {
                    if on { o.extend(c.to_lowercase()) } else { o.extend(c.to_uppercase()) }
                    on = c.is_alphabetic();
                }
                text(o)
            }
            "CONCATENATE" => text(a.iter().map(|x| self.s(x)).collect::<Res<Vec<_>>>()?.concat()),
            "CONCAT" => {
                let mut o = String::new();
                for x in a { for v in self.spread(self.val(x)?)?.v { o += &v.text()? } }
                text(o)
            }
            "TEXTJOIN" => {
                let (sep, skip) = (self.s(&a[0])?, self.one(&a[1])?.truth()?);
                let mut l = vec![];
                for x in &a[2..] { for v in self.spread(self.val(x)?)?.v { l.push(v.text()?) } }
                l.retain(|t| !skip || !t.is_empty());
                text(l.join(&*sep))
            }
            "TEXT" => {
                let (v, f) = (self.one(&a[0])?.ok()?, self.s(&a[1])?);
                if f.len() > 255 { return er(VALUE) }
                if f.is_empty() { return text("") }
                match &v {
                    V::T(t) => match typed(t, self.m.now) { Some((n, _)) => text(numfmt::format(n, &f, self.m.date1904).0), None => text(numfmt::Code::new(&f).text(t)) },
                    V::B(_) => text(v.text()?),
                    v => text(numfmt::format(v.num()?, &f, self.m.date1904).0),
                }
            }
            "VALUE" | "DATEVALUE" | "TIMEVALUE" => {
                let v = self.one(&a[0])?.ok()?;
                let n = match &v { V::T(t) => typed(t, self.m.now).ok_or(Stop::Er(VALUE))?.0, V::N(n) if name == "VALUE" => *n, V::None if name == "VALUE" => 0.0, _ => return er(VALUE) };
                num(match name { "DATEVALUE" => n.floor(), "TIMEVALUE" => n.fract(), _ => n })
            }
            "REPT" => {
                let (s, n) = (self.s(&a[0])?, self.count(a, 1, 0.0)?);
                if s.len() * n > 1 << 17 { er(VALUE) } else { text(s.repeat(n)) }
            }
            "EXACT" => truth(self.s(&a[0])? == self.s(&a[1])?),
            "CHAR" | "UNICHAR" => {
                let n = self.n(&a[0])? as u32;
                if n == 0 || name == "CHAR" && n > 255 { return er(VALUE) }
                // 한국어 윈도우의 128~255는 두 바이트 글자의 앞쪽이라 혼자서는 글자가 되지 않는다.
                char::from_u32(n).map_or(er(VALUE), |c| text(c.to_string()))
            }
            "CODE" | "UNICODE" => {
                let c = self.s(&a[0])?.chars().next().ok_or(Stop::Er(VALUE))?;
                if name == "UNICODE" || c.is_ascii() { return num(c as u32 as f64) }
                let (b, _, _) = encoding_rs::EUC_KR.encode(c.encode_utf8(&mut [0; 4])).0.iter().fold((0u32, 0, 0), |m, b| (m.0 << 8 | *b as u32, 0, 0));
                num(b as f64)
            }
            "T" => Ok(Val::One(match self.one(&a[0])?.ok()? { v @ V::T(_) => v, _ => V::T("".into()) })),
            "N" => Ok(Val::One(match self.one(&a[0])?.ok()? { V::T(_) => V::N(0.0), v => V::N(v.num()?) })),

            // ── 날짜 ──
            "TODAY" => num(self.m.now.floor()),
            "NOW" => num(self.m.now),
            "DATE" => {
                let (y, m, d) = (self.n(&a[0])? as i64, self.n(&a[1])? as i64, self.n(&a[2])? as i64);
                if !(0..10_000).contains(&y) || m.abs() > 200_000 || d.abs() > 4_000_000 { return er(NUM) }
                self.serial(if y < 1900 { y + 1900 } else { y }, m, d)
            }
            "TIME" => {
                let s = self.n(&a[0])?.trunc() * 3600.0 + self.n(&a[1])?.trunc() * 60.0 + self.n(&a[2])?.trunc();
                if s < 0.0 { er(NUM) } else { num(s % 86_400.0 / 86_400.0) }
            }
            "YEAR" => num(self.date(&a[0])?.0 as f64),
            "MONTH" => num(self.date(&a[0])?.1 as f64),
            "DAY" => num(self.date(&a[0])?.2 as f64),
            "HOUR" => num((self.clock(&a[0])? / 3600) as f64),
            "MINUTE" => num((self.clock(&a[0])? / 60 % 60) as f64),
            "SECOND" => num((self.clock(&a[0])? % 60) as f64),
            "WEEKDAY" => {
                let (n, k) = (self.n(&a[0])?, self.nth(a, 1, 1.0)?);
                if n < 0.0 { return er(NUM) }
                let d = self.weekday(n as i64);
                num(match k as i32 { 1 | 17 => d + 1, 2 | 11 => (d + 6) % 7 + 1, 3 => (d + 6) % 7, k @ 12..=16 => (d + 17 - k as i64) % 7 + 1, _ => return er(NUM) } as f64)
            }
            "WEEKNUM" | "ISOWEEKNUM" => {
                let ((y, _, _), n, k) = (self.date(&a[0])?, self.n(&a[0])? as i64, if name == "WEEKNUM" { self.nth(a, 1, 1.0)? } else { 21.0 });
                let first = |y| serial(y, 1, 1, self.m.date1904) as i64;
                if k == 21.0 {
                    // 목요일이 든 주를 그 해의 주로 친다.
                    let thu = n - (self.weekday(n) + 6) % 7 + 3;
                    let y = numfmt::civil(thu, self.m.date1904).0;
                    return num(((thu - first(y)) / 7 + 1) as f64);
                }
                let from = match k as i64 { 1 | 17 => 0, 2 | 11 => 1, k @ 12..=16 => k - 10, _ => return er(NUM) };
                num(((n - first(y) + (self.weekday(first(y)) - from).rem_euclid(7)) / 7 + 1) as f64)
            }
            "EDATE" | "EOMONTH" => {
                let ((y, m, d), n) = (self.date(&a[0])?, self.n(&a[1])?.trunc());
                if n.abs() > 120_000.0 { return er(NUM) }
                let m = m + n as i64;
                if name == "EOMONTH" { return self.serial(y, m + 1, 0) }
                self.serial(y, m, d.min(length(y, m)))
            }
            "DAYS" => num(self.n(&a[0])?.trunc() - self.n(&a[1])?.trunc()),
            "DATEDIF" => {
                let (x, y) = (self.n(&a[0])?.trunc(), self.n(&a[1])?.trunc());
                if x > y { return er(NUM) }
                let ((y0, m0, d0), (y1, m1, d1)) = (self.date(&a[0])?, self.date(&a[1])?);
                let months = (y1 - y0) * 12 + m1 - m0 - (d1 < d0) as i64;
                num(match self.s(&a[2])?.to_uppercase().as_str() {
                    "Y" => months / 12,
                    "M" => months,
                    "D" => (y - x) as i64,
                    "YM" => months % 12,
                    "MD" => if d1 >= d0 { d1 - d0 } else { days(y1, m1, d1) - days(y1, m1 - 1, d0) },
                    "YD" => days(y1, m1, d1) - days(y1 - ((m1, d1) < (m0, d0)) as i64, m0, d0),
                    _ => return er(NUM),
                } as f64)
            }
            "NETWORKDAYS" => {
                let (x, y, off) = (self.n(&a[0])? as i64, self.n(&a[1])? as i64, self.holidays(a.get(2))?);
                let work = |d: &i64| !matches!(self.weekday(*d), 0 | 6) && !off.contains(d);
                let n = (x.min(y)..=x.max(y)).filter(work).count() as f64;
                num(if x > y { -n } else { n })
            }
            "WORKDAY" => {
                let (mut d, n, off) = (self.n(&a[0])? as i64, self.n(&a[1])? as i64, self.holidays(a.get(2))?);
                if n.abs() > 2_000_000 { return er(NUM) }
                let mut left = n.abs();
                while left > 0 {
                    d += n.signum();
                    if d < 0 { return er(NUM) }
                    left -= (!matches!(self.weekday(d), 0 | 6) && !off.contains(&d)) as i64;
                }
                num(d as f64)
            }

            // ── 정보 ──
            "ISBLANK" => is(|v| *v == V::None),
            "ISNUMBER" => is(|v| matches!(v, V::N(_))),
            "ISTEXT" => is(|v| matches!(v, V::T(_))),
            "ISNONTEXT" => is(|v| !matches!(v, V::T(_))),
            "ISLOGICAL" => is(|v| matches!(v, V::B(_))),
            "ISERROR" => is(|v| matches!(v, V::E(_))),
            "ISERR" => is(|v| matches!(v, V::E(e) if *e != NA)),
            "ISNA" => is(|v| *v == V::E(NA)),
            "ISEVEN" => truth(self.n(&a[0])?.trunc() % 2.0 == 0.0),
            "ISODD" => truth(self.n(&a[0])?.trunc() % 2.0 != 0.0),
            "NA" => er(NA),

            // ── 돈 ──
            "PMT" => num(payment(self.n(&a[0])?, self.n(&a[1])?, self.n(&a[2])?, self.nth(a, 3, 0.0)?, self.nth(a, 4, 0.0)?)),
            "FV" => num(future(self.n(&a[0])?, self.n(&a[1])?, self.n(&a[2])?, self.nth(a, 3, 0.0)?, self.nth(a, 4, 0.0)?)),
            "IPMT" | "PPMT" => {
                let (r, k, n, pv, fv, kind) = (self.n(&a[0])?, self.n(&a[1])?, self.n(&a[2])?, self.n(&a[3])?, self.nth(a, 4, 0.0)?, self.nth(a, 5, 0.0)?);
                if k < 1.0 || k > n { return er(NUM) }
                let p = payment(r, n, pv, fv, kind);
                let i = if kind != 0.0 { if k == 1.0 { 0.0 } else { (future(r, k - 2.0, p, pv, 1.0) - p) * r } } else { future(r, k - 1.0, p, pv, 0.0) * r };
                num(if name == "IPMT" { i } else { p - i })
            }
            "PV" => {
                let (r, n, p, fv, kind) = (self.n(&a[0])?, self.n(&a[1])?, self.n(&a[2])?, self.nth(a, 3, 0.0)?, self.nth(a, 4, 0.0)?);
                let g = (1.0 + r).powf(n);
                num(if r == 0.0 { -(fv + p * n) } else { -(fv + p * (1.0 + r * kind) * (g - 1.0) / r) / g })
            }
            "NPER" => {
                let (r, p, pv, fv, kind) = (self.n(&a[0])?, self.n(&a[1])?, self.n(&a[2])?, self.nth(a, 3, 0.0)?, self.nth(a, 4, 0.0)?);
                if r == 0.0 { return if p == 0.0 { er(NUM) } else { num(-(pv + fv) / p) } }
                let q = p * (1.0 + r * kind) / r;
                num(((q - fv) / (q + pv)).ln() / (1.0 + r).ln())
            }
            "RATE" => {
                let (n, p, pv, fv, kind) = (self.n(&a[0])?, self.n(&a[1])?, self.n(&a[2])?, self.nth(a, 3, 0.0)?, self.nth(a, 4, 0.0)?);
                solve(self.nth(a, 5, 0.1)?, |r| future(r, n, p, pv, kind) - fv)
            }
            "NPV" => {
                let r = self.n(&a[0])?;
                num(self.nums(&a[1..])?.iter().enumerate().map(|(i, v)| v / (1.0 + r).powi(i as i32 + 1)).sum())
            }
            "IRR" => {
                let l = self.nums(&a[..1])?;
                if !l.iter().any(|v| *v > 0.0) || !l.iter().any(|v| *v < 0.0) { return er(NUM) }
                solve(self.nth(a, 1, 0.1)?, |r| l.iter().enumerate().map(|(i, v)| v / (1.0 + r).powi(i as i32)).sum())
            }
            "SLN" => {
                let n = self.n(&a[2])?;
                if n == 0.0 { er(DIV) } else { num((self.n(&a[0])? - self.n(&a[1])?) / n) }
            }
            _ => cannot(name),
        }
    }
}
