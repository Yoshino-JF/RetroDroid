// Day 1 cold fixture only. Keep the local test trace separate from guest data.
#[derive(Default)]
struct MotionProbe {
    trace: std::collections::BTreeMap<u32,Vec<(u32,u32,u32,u32)>>,
    initial_ammo: Vec<bool>,
    released_ammo: Vec<bool>,
    wave_ammo: Vec<bool>,
    wave_cash: Vec<bool>,
}

impl MotionProbe {
    fn load(&mut self, count:u32)->Result<(),String> {
        let input=std::fs::read_to_string("motion.txt").map_err(|e|format!("motion: {e}"))?;
        let mut active=[false;2];
        let mut last=240;
        for line in input.lines() {
            let fields=line.split_whitespace().map(str::parse::<u32>).collect::<Result<Vec<_>,_>>()
                .map_err(|_|"invalid motion value")?;
            let &[frame,id,action,x,y]=fields.as_slice() else {return Err("invalid motion row".into());};
            if frame<241 || frame>count || frame<last || id>1 || x>=1024 || y>=512 || action>2 {
                return Err("motion out of range".into());
            }
            let events=self.trace.entry(frame).or_default();
            if events.iter().any(|e|e.0==id) || active[id as usize]!=(action!=0) {
                return Err("invalid pointer state".into());
            }
            active[id as usize]=action!=1;
            events.push((id,action,x,y));
            last=frame;
        }
        if self.trace.is_empty() || active.contains(&true) {return Err("incomplete gesture".into());}
        Ok(())
    }

    fn checkpoint(i:u32)->bool {
        matches!(i,240|300|360|390|420|450|480|540|630|750|840|900|990|1080) ||
            (i>1080 && i%30==0)
    }

    // Bottom-up 1024x512 readback. Check HUD regions independently of whether
    // optional PNG capture is enabled. These are layout checks, not OCR.
    fn check(&mut self, index:u32, rgba:&[u8])->Result<(),String> {
        let pixel=|x:usize,y:usize| {
            let at=((511-y)*1024+x)*4;
            &rgba[at..at+3]
        };
        let pale=|x1:usize,y1:usize,x2:usize,y2:usize| {
            (y1..y2).map(|y|(x1..x2).filter(|&x|pixel(x,y).iter().all(|&v|v>200)).count()).sum::<usize>()
        };
        // Red low-ammo warning alternates with white digits. Ignore the hue.
        let mut mask=Vec::new();
        for y in 81..98 {
            for x in 885..921 {mask.push(pixel(x,y).iter().any(|&v|v>200));}
        }
        if index==240 {self.initial_ammo=mask.clone();}
        if index==450 {self.released_ammo=mask.clone();}
        let delta=mask.iter().zip(&self.initial_ammo).filter(|(a,b)|a!=b).count();
        let ink=mask.iter().filter(|&&v|v).count();
        let stick=pale(137,329,153,341);
        let shoot=pale(589,318,693,340);
        let options=pale(208,31,464,51);
        if index>480 {
            // A raised SCORPION briefly covers the green shutter during
            // reload. Check it clears again without spending ammunition.
            let raised=(190..240).map(|y|(490..552).filter(|&x|{
                let p=pixel(x,y);
                p[0].saturating_sub(p[1])>30 && p[0].saturating_sub(p[2])>40
            }).count()).sum::<usize>();
            let red=|x1:usize,y1:usize,x2:usize,y2:usize| {
                (y1..y2).map(|y|(x1..x2).filter(|&x|{
                    let p=pixel(x,y);
                    p[0]>120 && p[1]<40 && p[2]<40
                }).count()).sum::<usize>()
            };
            let objective=pale(305,144,721,173);
            let radar=red(95,14,249,131);
            let aim=red(468,250,490,261)+red(534,250,557,261)+red(505,215,520,235);
            let hits=pale(282,91,371,147);
            let life=red(300,36,390,53);
            // Compare the HUD against the quiet interval after the first
            // enemy. Changes are pixel counts, not currency or kill counts.
            if index>=1080 {
                let mut cash=Vec::new();
                for y in 71..89 {
                    for x in 292..354 {cash.push(pixel(x,y).iter().all(|&v|v>200));}
                }
                if index==1080 {
                    self.wave_ammo=mask.clone();
                    self.wave_cash=cash;
                } else {
                    let ammo_delta=mask.iter().zip(&self.wave_ammo).filter(|(a,b)|a!=b).count();
                    let cash_delta=cash.iter().zip(&self.wave_cash).filter(|(a,b)|a!=b).count();
                    let heading=pale(385,5,641,25);
                    let wide=pale(285,5,385,25)+pale(641,5,743,25);
                    let marker=(9..49).map(|y|(91..137).filter(|&x|{
                        let p=pixel(x,y);
                        p[1]>130 && p[1].saturating_sub(p[0].max(p[2]))>75
                    }).count()).sum::<usize>();
                    eprintln!("FRAME wave index={index} heading={heading} radar={radar} aim={aim} hits={hits} life={life} ammoDelta={ammo_delta} cashDelta={cash_delta} wide={wide} marker={marker}");
                    if index>2880 {
                        let (mut count,mut sx,mut sy)=(0,0,0);
                        for y in 8..158 {
                            for x in 78..265 {
                                let p=pixel(x,y);
                                if p[1]>125 && p[1].saturating_sub(p[0].max(p[2]))>75 {
                                    count+=1;
                                    sx+=x;
                                    sy+=y;
                                }
                            }
                        }
                        let (x,y)=(sx/count.max(1),sy/count.max(1));
                        let left=pale(66,378,84,394);
                        eprintln!("FRAME garage index={index} green={count} x={x} y={y} up={stick} left={left}");
                        if index>=3900 {
                            let title=red(140,93,410,114);
                            let close=red(833,87,931,121);
                            eprintln!("FRAME settlement index={index} title={title} close={close}");
                            if index==4140 && (title<1200 || close<600) {
                                return Err("missing Day 1 settlement dialog".into());
                            }
                        }
                        if (3450..3900).contains(&index) {
                            let title_l=pale(325,216,460,258);
                            let title_r=pale(460,216,706,258);
                            let loading=red(350,202,580,267);
                            eprintln!("FRAME result index={index} left={title_l} right={title_r} loading={loading}");
                        }
                    }
                    return Ok(());
                }
            }
            let changed=mask.iter().zip(&self.released_ammo).filter(|(a,b)|a!=b).count();
            eprintln!("FRAME battle index={index} raised={raised} objective={objective} radar={radar} aim={aim} hits={hits} life={life} ammoDelta={changed}");
            let valid=match index {
                540=>raised>1300 && changed<8,
                630=>raised<180 && changed<8 && pale(885,81,921,98)>240,
                750=>objective>4600 && stick>120 && changed<8,
                840=>stick<30 && objective>4600 && radar>8 && changed<8,
                900=>radar>8 && aim>30 && hits<180 && changed<8,
                990=>changed>20 && ink>150 && hits>260,
                1080=>changed>20 && ink>150 && pale(385,5,641,25)>1500 && life>870,
                _=>false,
            };
            if !valid {return Err(format!("missing corridor response at {index}"));}
        }
        let (label,ok)=match index {
            240=>("move",pale(214,327,305,355)>800 && stick<30 && ink>250),
            300=>("aim",pale(668,203,822,225)>950 && pale(550,240,943,254)>1300 && stick>120),
            360=>("shoot",shoot>650 && stick>120 && delta<10),
            390=>("released",shoot>650 && stick<30 && delta<10),
            420=>("firing",shoot<150 && options>1200 && delta>20 && ink>160),
            450=>("stopped",options>1200 && delta>20 && ink>160),
            480=>("stable",options>1200 && delta>20 && ink>160 && self.released_ammo==mask),
            540=>("reload",options>1200),
            630=>("ready",options>1200),
            750=>("defend",options<600),
            840=>("radar",options<600),
            900=>("target",options<600),
            990=>("burst",options<600),
            1080=>("result",options<600),
            _=>return Err("unexpected gesture checkpoint".into()),
        };
        eprintln!("FRAME tutorial index={index} stage={label} stick={stick} shoot={shoot} options={options} ammoInk={ink} delta={delta} ok={ok}");
        if !ok {return Err(format!("missing tutorial response {label} at {index}"));}
        Ok(())
    }
}
