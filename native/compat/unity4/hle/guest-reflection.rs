// Unity 1.8.2's ReflectionHelper. Only the reviewed descriptors are exposed.
// Static values are owned by the guest. No Java service or network is launched.
const HELPER:&str="com/unity3d/player/ReflectionHelper";
const SERVICE:&str="com/unity3d/plugin/downloader/UnityDownloaderService";
const ACTIVITY:&str="com/unity3d/player/UnityPlayerActivity";
const CONTROLLER:&str="com/bda/controller/Controller";
const JAVA_CLASS:&str="java/lang/Class";
pub(crate) const APP:&str="android/app/Application";
pub(crate) const ACCOUNTS:&str="android/accounts/AccountManager";
pub(crate) const ACCOUNT_ARRAY:&str="[Landroid/accounts/Account;";
const ACCOUNT_GET:&str="(Landroid/content/Context;)Landroid/accounts/AccountManager;";
const ACCOUNT_ALL:&str="()[Landroid/accounts/Account;";
const ACCOUNT_TYPE:&str="(Ljava/lang/String;)[Landroid/accounts/Account;";

// The isolated guest has no Android accounts. Model an empty typed array,
// without querying the host, recording account types or returning a null.
pub(crate) fn dt_account_result(e:&Emu,slot:u32)->Option<&'static str> {
    let j=&e.hle.jni;
    let m=j.methods.get(e.arg(2).wrapping_sub(METHOD_BASE) as usize)?;
    let receiver=j.get(e.arg(1))?;
    let p=e.arg(3);
    let arg=||if (4096..=crate::mem::GUEST_SIZE as u32-4).contains(&p) && p%4==0 {
        j.get(e.mem.r32(p))
    } else {None};
    match (slot,m.class.as_str(),m.name.as_str(),m.sig.as_str(),receiver) {
        (36,ACTIVITY,"getApplication","()Landroid/app/Application;",JObj::Other(c)) if c==ACTIVITY=>Some(APP),
        (116,ACCOUNTS,"get",ACCOUNT_GET,JObj::Class(c)) if c==ACCOUNTS &&
            matches!(arg(),Some(JObj::Other(a)) if a==APP)=>Some(ACCOUNTS),
        (36,ACCOUNTS,"getAccounts",ACCOUNT_ALL,JObj::Other(c)) if c==ACCOUNTS=>Some(ACCOUNT_ARRAY),
        (36,ACCOUNTS,"getAccountsByType",ACCOUNT_TYPE,JObj::Other(c)) if c==ACCOUNTS &&
            matches!(arg(),Some(JObj::Str(_)))=>Some(ACCOUNT_ARRAY),
        _=>None,
    }
}
pub(crate) const TWITTER:&str="com/prime31/TwitterPlugin";
pub(crate) const FACEBOOK:&str="com/prime31/FacebookPlugin";
pub(crate) const KONTAGENT:&str="com/prime31/KontagentPlugin";
pub(crate) const CHARTBOOST:&str="com/prime31/ChartBoostPlugin";
const IAB:&str="com/prime31/IABPlugin";
const NOTIFICATIONS:&str="@NOTIFICATIONS@";
const EVENT:&str="(Ljava/lang/String;Ljava/util/Map;)V";
const NOTICE_LIST:&str="()[Ljava/lang/String;";
pub(crate) const STRING_ARRAY:&str="[Ljava/lang/String;";
pub(crate) const HASH_MAP:&str="java/util/HashMap";

// The cold desktop activity owns no Android alarms. Keep scheduled entries
// and the received inbox separate, just like NotificationScheduler.
#[derive(Default)]
struct DtNotifications {
    received:Vec<String>,
    scheduled:HashMap<i32,String>,
}

pub(crate) fn dt_notice_call(e:&Emu,slot:u32)->bool {
    let j=&e.hle.jni;
    let Some(m)=j.methods.get(e.arg(2).wrapping_sub(METHOD_BASE) as usize) else {return false};
    m.class==NOTIFICATIONS &&
        matches!(j.get(e.arg(1)),Some(JObj::Class(c)) if c==NOTIFICATIONS) &&
        matches!((slot,m.name.as_str(),m.sig.as_str()),
            (116,"receivedNotifications",NOTICE_LIST) |
            (143,"clearReceivedNotifications"|"cancelAllNotifications","()V"))
}

fn dt_notice_dispatch(e:&mut Emu)->Flow {
    let index=(e.arg(2)-METHOD_BASE) as usize;
    let j=&mut e.hle.jni;
    let result=match j.methods[index].name.as_str() {
        "receivedNotifications"=>{
            let items=j.dt_notices.received.clone();
            eprintln!("FRAME notices received={}",items.len());
            j.new_obj(JObj::DtStrings(items))
        }
        "clearReceivedNotifications"=>{
            eprintln!("FRAME notices cleared={}",j.dt_notices.received.len());
            j.dt_notices.received.clear();
            0
        }
        "cancelAllNotifications"=>{
            eprintln!("FRAME notices canceled={}",j.dt_notices.scheduled.len());
            j.dt_notices.scheduled.clear();
            0
        }
        _=>return Flow::Fault("unknown notification request".into()),
    };
    e.ret(result);
    Flow::Ret
}
const SESSION:&str="(Ljava/lang/String;ILjava/lang/String;ILjava/lang/String;Ljava/lang/String;Ljava/lang/String;)V";
const FACEBOOK_BASE:&str="com/prime31/FacebookPluginBase";
const TWO_STRINGS:&str="(Ljava/lang/String;Ljava/lang/String;)V";
const TAP_LOG:&str="com/tapjoy/TapjoyLog";
pub(crate) const TAP_CONNECT:&str="com/tapjoy/TapjoyConnectUnity";
const TAP_REQUEST:&str="(Landroid/content/Context;Ljava/lang/String;Ljava/lang/String;)V";
const TAP_ACTIVITY:&str="(Lcom.unity3d.player.UnityPlayerActivity;Ljava/lang/String;Ljava/lang/String;)V";

#[derive(Default)]
struct TapOffline {
    logging:Option<bool>,
    handler:Option<String>,
    pending:Option<String>,
    points_failure:Option<String>,
}

pub(crate) fn take_points_failure(e:&mut Emu)->Option<String> {
    e.hle.jni.dt_tap.points_failure.take()
}

pub(crate) fn take_tap_failure(e:&mut Emu)->Option<String> {
    e.hle.jni.dt_tap.pending.take()
}

pub(crate) fn dt_tap_call(e:&Emu)->bool {
    let j=&e.hle.jni;
    let Some(m)=j.methods.get(e.arg(2).wrapping_sub(METHOD_BASE) as usize) else {return false};
    if !matches!(j.get(e.arg(1)),Some(JObj::Class(c)) if c==&m.class) {return false;}
    let p=e.arg(3);
    if !(4096..=crate::mem::GUEST_SIZE as u32-8).contains(&p) || p%4!=0 {return false;}
    let first=e.mem.r32(p);
    match (m.class.as_str(),m.name.as_str(),m.sig.as_str()) {
        (TAP_LOG,"enableLogging","(Z)V")=>first<=1,
        (TAP_CONNECT,"setHandlerClass","(Ljava/lang/String;)V")=>j.string(first).as_deref()==Some("_Game"),
        (TAP_CONNECT,"requestTapjoyConnect",TAP_REQUEST)=>p<=crate::mem::GUEST_SIZE as u32-24 &&
            matches!(j.get(first),Some(JObj::Other(c)) if c==ACTIVITY) &&
            [8,16].iter().all(|off|matches!(j.get(e.mem.r32(p+off)),Some(JObj::Str(_)))),
        _=>false,
    }
}

fn dt_tap_dispatch(e:&mut Emu)->Flow {
    let (first,mid)=(e.mem.r32(e.arg(3)),e.arg(2));
    let j=&mut e.hle.jni;
    match j.methods[(mid-METHOD_BASE) as usize].name.as_str() {
        "enableLogging"=>{
            j.dt_tap.logging=Some(first!=0);
            eprintln!("FRAME tap logging={}",first!=0);
        }
        "setHandlerClass"=>{
            j.dt_tap.handler=j.string(first);
            eprintln!("FRAME tap handler set");
        }
        "requestTapjoyConnect"=>{
            let Some(handler)=j.dt_tap.handler.clone() else {return Flow::Fault("missing Tapjoy handler".into())};
            if j.dt_tap.pending.is_some() {return Flow::Fault("overlapping Tapjoy request".into());}
            j.dt_tap.pending=Some(handler);
            // DEX requestTapjoyConnect stores a new wrapper before attempting
            // the network connection. Failure does not invalidate that object.
            let handle=j.new_obj(JObj::Other(TAP_CONNECT.into()));
            j.dt_plugins.insert(TAP_CONNECT.into(),OfflinePlugin{handle,..Default::default()});
            eprintln!("FRAME tap queued offline failure");
        }
        _=>return Flow::Fault("unknown Tapjoy operation".into()),
    }
    e.ret(0);
    Flow::Ret
}

// These SDKs are disconnected. The singleton can receive a local config
// request, but no credentials are persisted and no login callback is sent.
#[derive(Default)]
struct OfflinePlugin {
    handle:u32,
    billing_unavailable:bool,
    requests:u32,
    cache_pending:u32,
    // Only tracks local lifecycle pairing. No analytics SDK session exists.
    start_pending:bool,
}

pub(crate) fn dt_iab_receiver(e:&Emu)->bool {
    let j=&e.hle.jni;
    matches!(j.get(e.arg(1)),Some(JObj::Other(c)) if c==IAB) &&
        j.dt_plugins.get(IAB).is_some_and(|plugin|plugin.handle==e.arg(1))
}

pub(crate) fn take_billing_unavailable(e:&mut Emu)->bool {
    e.hle.jni.dt_plugins.get_mut(IAB)
        .is_some_and(|plugin|std::mem::take(&mut plugin.billing_unavailable))
}

pub(crate) fn take_chart_failures(e:&mut Emu)->u32 {
    e.hle.jni.dt_plugins.get_mut(CHARTBOOST)
        .map_or(0,|p|std::mem::take(&mut p.cache_pending))
}

fn plugin_signature(class:&str,name:&str,sig:&str,stat:u32)->Option<&'static str> {
    match (class,name,sig,stat) {
        (NOTIFICATIONS,"receivedNotifications",NOTICE_LIST|"()Ljava/lang/Object;",1)=>Some(NOTICE_LIST),
        (NOTIFICATIONS,"clearReceivedNotifications"|"cancelAllNotifications","()V",1)=>Some("()V"),
        (TAP_LOG,"enableLogging","(Z)V",1)=>Some("(Z)V"),
        (TAP_CONNECT,"setHandlerClass","(Ljava/lang/String;)V",1)=>Some("(Ljava/lang/String;)V"),
        (TAP_CONNECT,"requestTapjoyConnect",TAP_ACTIVITY|TAP_REQUEST,1)=>Some(TAP_REQUEST),
        (TAP_CONNECT,"getTapPoints","()V",0)=>Some("()V"),
        (TAP_CONNECT,"getTapjoyConnectInstance","()Ljava/lang/Object;"|"()Lcom/tapjoy/TapjoyConnectUnity;",1)
            =>Some("()Lcom/tapjoy/TapjoyConnectUnity;"),
        // Only the offline object and the unsupported-service path.
        (IAB,"instance","()Ljava/lang/Object;"|"()Lcom/prime31/IABPlugin;",1)=>Some("()Lcom/prime31/IABPlugin;"),
        (IAB,"init","(Ljava/lang/String;)V",0)=>Some("(Ljava/lang/String;)V"),
        (IAB,"startCheckBillingAvailableRequest","()V",0)=>Some("()V"),
        (TWITTER,"instance","()Ljava/lang/Object;"|"()Lcom/prime31/TwitterPlugin;",1)=>Some("()Lcom/prime31/TwitterPlugin;"),
        (FACEBOOK,"instance","()Ljava/lang/Object;"|"()Lcom/prime31/FacebookPlugin;",1)=>Some("()Lcom/prime31/FacebookPlugin;"),
        (TWITTER|CHARTBOOST,"init",TWO_STRINGS,0)=>Some(TWO_STRINGS),
        (CHARTBOOST,"instance","()Ljava/lang/Object;"|"()Lcom/prime31/ChartBoostPlugin;",1)=>Some("()Lcom/prime31/ChartBoostPlugin;"),
        (CHARTBOOST,"hasCachedInterstitial","(Ljava/lang/String;)Z",0)=>Some("(Ljava/lang/String;)Z"),
        (CHARTBOOST,"hasCachedMoreApps","()Z",0)=>Some("()Z"),
        (CHARTBOOST,"cacheInterstitial","(Ljava/lang/String;)V",0)=>Some("(Ljava/lang/String;)V"),
        (FACEBOOK,"init","()V",0)=>Some("()V"),
        (KONTAGENT,"instance","()Ljava/lang/Object;"|"()Lcom/prime31/KontagentPlugin;",1)=>Some("()Lcom/prime31/KontagentPlugin;"),
        (KONTAGENT,"stopSession","()V",0)=>Some("()V"),
        (KONTAGENT,"customEvent",EVENT|"(Ljava/lang/String;Ljava/util/HashMap;)V"|
            "(Ljava/lang/String;Ljava.util.HashMap;)V"|
            "(Ljava/lang/String;Ljava/lang/Object;)V",0)=>Some(EVENT),
        // Unity may infer Object for null arguments. Only the five reference
        // positions can be widened, and all actual handles are checked below.
        (KONTAGENT,"startSession",s,0) if s.replace("Ljava/lang/Object;","Ljava/lang/String;")==SESSION=>Some(SESSION),
        _=>None,
    }
}

pub(crate) fn dt_plugin_call(e:&Emu,slot:u32)->bool {
    let j=&e.hle.jni;
    let Some(m)=j.methods.get(e.arg(2).wrapping_sub(METHOD_BASE) as usize) else {return false};
    let Some(sig)=plugin_signature(&m.class,&m.name,&m.sig,u32::from(slot==116)) else {return false};
    if sig!=m.sig {return false;}
    if slot==116 {return matches!(j.get(e.arg(1)),Some(JObj::Class(c)) if c==&m.class);}
    if !matches!(j.get(e.arg(1)),Some(JObj::Other(c)) if c==&m.class) ||
        !j.dt_plugins.get(&m.class).is_some_and(|plugin|plugin.handle==e.arg(1)) {return false;}
    if slot==39 && m.class==CHARTBOOST {
        let p=e.arg(3);
        return m.name=="hasCachedMoreApps" || (m.name=="hasCachedInterstitial" &&
            (4096..=crate::mem::GUEST_SIZE as u32-8).contains(&p) && p%4==0 &&
            matches!(j.get(e.mem.r32(p)),Some(JObj::Str(_))));
    }
    if slot!=63 || !sig.ends_with('V') {return false;}
    if m.class==TAP_CONNECT {return m.name=="getTapPoints" && sig=="()V";}
    if m.class==FACEBOOK {return true;}
    let va=e.arg(3);
    if m.class==IAB {
        return match m.name.as_str() {
            "init"=>(4096..=crate::mem::GUEST_SIZE as u32-8).contains(&va) && va%4==0 &&
                matches!(j.get(e.mem.r32(va)),Some(JObj::Str(_))),
            "startCheckBillingAvailableRequest"=>j.dt_plugins[IAB].requests>0,
            _=>false,
        };
    }
    if m.class==CHARTBOOST && m.name=="cacheInterstitial" {
        return (4096..=crate::mem::GUEST_SIZE as u32-8).contains(&va) && va%4==0 &&
            matches!(j.get(e.mem.r32(va)),Some(JObj::Str(_)));
    }
    if m.class==KONTAGENT {
        if m.name=="stopSession" {return sig=="()V";}
        if m.name=="customEvent" {
            return (4096..=crate::mem::GUEST_SIZE as u32-16).contains(&va) && va%4==0 &&
                matches!(j.get(e.mem.r32(va)),Some(JObj::Str(_))) &&
                matches!(j.get(e.mem.r32(va+8)),Some(JObj::DtHeaders(_)));
        }
        return (4096..=crate::mem::GUEST_SIZE as u32-56).contains(&va) && va%4==0 &&
            [0,16,32,40,48].iter().all(|off|{
                let h=e.mem.r32(va+off);
                h==0 || matches!(j.get(h),Some(JObj::Str(_)))
            });
    }
    (4096..=crate::mem::GUEST_SIZE as u32-16).contains(&va) && va%4==0 &&
        [0,8].iter().all(|off|matches!(j.get(e.mem.r32(va+off)),Some(JObj::Str(_))))
}

fn dt_plugin_dispatch(e:&mut Emu,slot:u32)->Flow {
    let mid=e.arg(2);
    let va=e.arg(3);
    let j=&mut e.hle.jni;
    let owner=j.methods[(mid-METHOD_BASE) as usize].class.clone();
    let result=if slot==116 && owner==TAP_CONNECT {
        let handle=j.dt_plugins.get(TAP_CONNECT).map_or(0,|plugin|plugin.handle);
        eprintln!("FRAME connector wrapper present={}",handle!=0);
        handle
    } else if slot==116 {
        if let Some(plugin)=j.dt_plugins.get(&owner) {plugin.handle} else {
            let handle=j.new_obj(JObj::Other(owner.clone()));
            j.dt_plugins.insert(owner.clone(),OfflinePlugin{handle,..Default::default()});
            eprintln!("FRAME offline singleton {owner}");
            handle
        }
    } else {
        if slot==39 {
            // Fresh diagnostic process. No ad inventory, no download service.
            eprintln!("FRAME offline ChartBoost cache empty");
            e.ret(0);
            return Flow::Ret;
        }
        if owner==TAP_CONNECT {
            let Some(handler)=j.dt_tap.handler.clone() else {return Flow::Fault("missing points handler".into())};
            if j.dt_tap.points_failure.is_some() {return Flow::Fault("overlapping points query".into());}
            j.dt_tap.points_failure=Some(handler);
            eprintln!("FRAME points queued offline failure");
            e.ret(0);
            return Flow::Ret;
        }
        if owner==KONTAGENT && j.methods[(mid-METHOD_BASE) as usize].name=="customEvent" {
            let Some(JObj::DtHeaders(map))=j.get(e.mem.r32(va+8)) else {
                return Flow::Fault("missing event properties".into());
            };
            // Do not log arbitrary payloads, send telemetry or start sessions.
            let equip=map.get("st1").is_some_and(|s|s=="Game") &&
                map.get("st2").is_some_and(|s|s=="Equip");
            eprintln!("FRAME offline event fields={} equip={equip} session=false",map.len());
            e.ret(0);
            return Flow::Ret;
        }
        let plugin=j.dt_plugins.get_mut(&owner).unwrap();
        if owner==IAB {
            // init -> IABPlugin$1$1.onServiceConnected -> availability check.
            // Never bind a real service, retain a key, or confirm a transaction.
            if plugin.billing_unavailable {return Flow::Fault("overlapping billing check".into());}
            plugin.requests=plugin.requests.saturating_add(1);
            plugin.billing_unavailable=true;
            eprintln!("FRAME iab queued unavailable method={}",j.methods[(mid-METHOD_BASE) as usize].name);
            e.ret(0);
            return Flow::Ret;
        }
        if owner==CHARTBOOST && j.methods[(mid-METHOD_BASE) as usize].name=="cacheInterstitial" {
            if plugin.requests==0 || plugin.cache_pending>=16 {
                return Flow::Fault("ChartBoost cache request before init or overflow".into());
            }
            plugin.cache_pending+=1;
            eprintln!("FRAME chart queued offline failure");
            e.ret(0);
            return Flow::Ret;
        }
        if owner==KONTAGENT && j.methods[(mid-METHOD_BASE) as usize].name=="stopSession" {
            // Focus loss and pause may both stop the same local attempt.
            let paired=std::mem::take(&mut plugin.start_pending);
            eprintln!("FRAME offline analytics stop paired={paired} requests={} session=false",plugin.requests);
            e.ret(0);
            return Flow::Ret;
        }
        plugin.requests=plugin.requests.saturating_add(1);
        if owner==KONTAGENT {
            plugin.start_pending=true;
            // Offline analytics sink: drop the event, never send it or
            // broadcast a success callback. Only count attempted requests.
            eprintln!("FRAME offline analytics dropped={} session=false",plugin.requests);
        } else {
            eprintln!("FRAME offline config {owner} requests={} session=false",plugin.requests);
        }
        0 // JNI void
    };
    e.ret(result);
    Flow::Ret
}
const MOGA_CREATE:&str="(Landroid/content/Context;)Lcom/bda/controller/Controller;";

// JNI *MethodA calls only. The disconnected service and mIsBound are
// distinct in the APK: init requests a binding even without a callback.
pub(crate) fn dt_controller_call(e:&Emu,slot:u32)->bool {
    let j=&e.hle.jni;
    let Some(m)=j.methods.get(e.arg(2).wrapping_sub(METHOD_BASE) as usize) else {return false};
    if m.class!=CONTROLLER {return false;}
    let p=e.arg(3);
    let arg=(4096..=crate::mem::GUEST_SIZE as u32-4).contains(&p) && p%4==0;
    if slot==116 {
        return m.name=="getInstance" && m.sig==MOGA_CREATE && arg &&
            matches!(j.get(e.arg(1)),Some(JObj::Class(c)) if c==CONTROLLER) &&
            matches!(j.get(e.mem.r32(p)),Some(JObj::Other(c)) if c==ACTIVITY);
    }
    if !matches!(j.get(e.arg(1)),Some(JObj::DtController{..})) {return false;}
    match (slot,m.name.as_str(),m.sig.as_str()) {
        (39,"init","()Z")|(63,"onPause"|"onResume"|"exit","()V")=>true,
        (51,"getState"|"getInfo"|"getKeyCode","(I)I")|(57,"getAxisValue","(I)F")=>arg,
        _=>false,
    }
}

fn dt_controller_dispatch(e:&mut Emu,slot:u32)->Flow {
    if slot==116 {
        let h=e.hle.jni.new_obj(JObj::DtController{bound:false,event:0});
        eprintln!("FRAME controller created service=false");
        e.ret(h);
        return Flow::Ret;
    }
    let (receiver,method)=(e.arg(1),e.arg(2));
    let j=&mut e.hle.jni;
    let name=j.methods[(method-METHOD_BASE) as usize].name.as_str();
    let Some(JObj::DtController{bound,event})=j.objs[((receiver-HANDLE_BASE)/4) as usize].as_mut()
        else {return Flow::Fault("invalid controller".into())};
    let result=match name {
        "init"=>{*bound=true;1},
        "exit"=>{*bound=false;0},
        "onResume"=>{*event=5;0},
        "onPause"=>{*event=6;0},
        "getKeyCode"=>1, // DEX defaults to ACTION_UP in absence of service
        "getState"|"getInfo"|"getAxisValue"=>0, // SoftFP +0.0 also has all bits clear.
        _=>return Flow::Fault("unsupported controller call".into()),
    };
    if slot==39 || slot==63 {
        eprintln!("FRAME controller {name} bound={bound} event={event} service=false");
    }
    e.ret(result);
    Flow::Ret
}
const MANAGER:&str="android/content/pm/PackageManager";
const INFO:&str="android/content/pm/PackageInfo";

pub(crate) fn dt_version_field(e:&Emu)->bool {
    let j=&e.hle.jni;
    matches!(j.get(e.arg(1)),Some(JObj::Other(c)) if c==INFO) &&
        j.fields.get(e.arg(2).wrapping_sub(FIELD_BASE) as usize)
            .is_some_and(|(c,f,s)|c==INFO && f=="versionCode" && s=="I")
}

pub(crate) fn dt_package_query(e:&Emu,m:&Method)->bool {
    if m.class==HASH_MAP && m.name=="getClass" && m.sig=="()Ljava/lang/Class;" {
        return matches!(e.hle.jni.get(e.arg(1)),Some(JObj::DtHeaders(_)));
    }
    if m.class==STRING_ARRAY && m.name=="getClass" && m.sig=="()Ljava/lang/Class;" {
        return matches!(e.hle.jni.get(e.arg(1)),Some(JObj::DtStrings(_)));
    }
    if m.class==CONTROLLER && m.name=="getClass" && m.sig=="()Ljava/lang/Class;" {
        return matches!(e.hle.jni.get(e.arg(1)),Some(JObj::DtController{..}));
    }
    if m.class==JAVA_CLASS && m.name=="getName" && m.sig=="()Ljava/lang/String;" {
        return matches!(e.hle.jni.get(e.arg(1)),Some(JObj::Class(c)) if matches!(c.as_str(),ACTIVITY|CONTROLLER|STRING_ARRAY|HASH_MAP|APP|ACCOUNTS|ACCOUNT_ARRAY));
    }
    if !matches!(e.hle.jni.get(e.arg(1)),Some(JObj::Other(c)) if c==&m.class) {return false;}
    match (m.class.as_str(),m.name.as_str(),m.sig.as_str()) {
        (ACTIVITY|APP|ACCOUNTS|ACCOUNT_ARRAY,"getClass","()Ljava/lang/Class;")=>true,
        (ACTIVITY,"getPackageManager","()Landroid/content/pm/PackageManager;")=>true,
        (MANAGER,"getPackageInfo","(Ljava/lang/String;I)Landroid/content/pm/PackageInfo;")=>{
            let p=e.arg(3);
            (4096..=crate::mem::GUEST_SIZE as u32-16).contains(&p) &&
                e.hle.jni.string(e.mem.r32(p)).as_deref()==Some("@PACKAGE@") &&
                e.mem.r32(p+8)==0
        }
        _=>false,
    }
}

pub(crate) fn dt_current_activity(e:&Emu,cls:u32,id:u32)->bool {
    let j=&e.hle.jni;
    let Some((owner,field,sig))=j.fields.get(id.wrapping_sub(FIELD_BASE) as usize) else {return false};
    matches!(j.get(cls),Some(JObj::Class(c)) if c==owner) && owner=="com/unity3d/player/UnityPlayer"
        && field=="currentActivity" && sig=="Landroid/app/Activity;"
}

fn dt_method_ref(j:&mut Jni,owner:String,name:String,sig:String)->u32 {
    let key=(owner.clone(),name.clone(),sig.clone());
    let id=if let Some(&i)=j.method_ids.get(&key) {i} else {
        let i=METHOD_BASE+j.methods.len() as u32;
        j.methods.push(Method{class:owner,name,sig});
        j.method_ids.insert(key,i);
        i
    };
    j.new_obj(JObj::DtMethod(id))
}

fn dt_reflect(e:&mut Emu)->Result<u32,String> {
    let j=&mut e.hle.jni;
    let (cls,mid,va)=(e.cpu.r[1],e.cpu.r[2],e.cpu.r[3]);
    let m=j.methods.get(mid.wrapping_sub(METHOD_BASE) as usize).ok_or("bad reflection method id")?;
    if m.class!=HELPER || !matches!(j.get(cls),Some(JObj::Class(c)) if c==HELPER)
        || va%4!=0 || !(4096..=crate::mem::GUEST_SIZE as u32-8).contains(&va) {
        return Err(format!("unreviewed static call {}.{}{}",m.class,m.name,m.sig));
    }
    let Some(JObj::Class(target))=j.get(e.mem.r32(va)) else {return Err("missing reflection class".into())};
    let owner=target.clone();
    // Unlike getMethodID, getConstructorID takes just a class and descriptor.
    if m.name=="getConstructorID" &&
        m.sig=="(Ljava/lang/Class;Ljava/lang/String;)Ljava/lang/reflect/Constructor;" {
        let sig=j.string(e.mem.r32(va+4)).ok_or("missing constructor descriptor")?;
        if !matches!((owner.as_str(),sig.as_str()),("java/util/HashMap","()V")|
                ("java/lang/String","(Ljava/lang/String;)V")) {
            return Err(format!("unreviewed reflected constructor {owner}{sig}"));
        }
        return Ok(dt_method_ref(j,owner,"<init>".into(),sig));
    }
    if va>crate::mem::GUEST_SIZE as u32-16 {return Err("incomplete reflection arguments".into());}
    let name=j.string(e.mem.r32(va+4)).ok_or("no reflection name")?;
    let sig=j.string(e.mem.r32(va+8)).ok_or("no reflection signature")?;
    let is_static=e.mem.r32(va+12);
    let desc=(owner.as_str(),name.as_str(),sig.as_str(),is_static);
    if m.name=="getFieldID" &&
        m.sig=="(Ljava/lang/Class;Ljava/lang/String;Ljava/lang/String;Z)Ljava/lang/reflect/Field;" &&
        matches!(desc,(INFO,"versionCode","I",0)|(SERVICE,"BASE64_PUBLIC_KEY","Ljava/lang/String;",1)|(SERVICE,"SALT","[B",1)|
                 ("com/unity3d/player/UnityPlayer","currentActivity","Ljava/lang/Object;"|"Landroid/app/Activity;",1)) {
        // ReflectionHelper allows compatible reference types. Store the
        // declared field descriptor even when C# requested Object.
        let actual=if name=="currentActivity" {"Landroid/app/Activity;".into()} else {sig};
        let key=(owner,name,actual);
        let index=if let Some(i)=j.fields.iter().position(|x|x==&key) {i} else {
            j.fields.push(key);
            j.fields.len()-1
        };
        return Ok(j.new_obj(JObj::DtField(FIELD_BASE+index as u32)));
    }
    if m.name=="getMethodID" &&
        m.sig=="(Ljava/lang/Class;Ljava/lang/String;Ljava/lang/String;Z)Ljava/lang/reflect/Method;" &&
        (plugin_signature(&owner,&name,&sig,is_static).is_some() ||
        matches!(desc,("android/os/Environment","getExternalStorageState","()Ljava/lang/String;",1)|
                      ("java/util/HashMap","put","(Ljava/lang/Object;Ljava/lang/Object;)Ljava/lang/Object;",0)|
                      ("android/os/Environment","getExternalStorageDirectory","()Ljava/io/File;"|"()Ljava/lang/Object;",1)|
                      (ACTIVITY,"getPackageName","()Ljava/lang/String;",0)|
                      (ACTIVITY|CONTROLLER|STRING_ARRAY|HASH_MAP|APP|ACCOUNTS|ACCOUNT_ARRAY,"getClass","()Ljava/lang/Object;"|"()Ljava/lang/Class;",0)|
                      (ACTIVITY,"getApplication","()Ljava/lang/Object;"|"()Landroid/app/Application;",0)|
                      (ACCOUNTS,"get","(Landroid.app.Application;)Ljava/lang/Object;"|"(Landroid/app/Application;)Ljava/lang/Object;"|ACCOUNT_GET,1)|
                      (ACCOUNTS,"getAccounts","()Ljava/lang/Object;"|ACCOUNT_ALL,0)|
                      (ACCOUNTS,"getAccountsByType","(Ljava/lang/String;)Ljava/lang/Object;"|ACCOUNT_TYPE,0)|
                      (JAVA_CLASS,"getName","()Ljava/lang/String;",0)|
                      (CONTROLLER,"getInstance","(Lcom.unity3d.player.UnityPlayerActivity;)Ljava/lang/Object;"|MOGA_CREATE,1)|
                      (CONTROLLER,"init","()Z",0)|
                      (CONTROLLER,"onPause"|"onResume"|"exit","()V",0)|
                      (CONTROLLER,"getState"|"getInfo"|"getKeyCode","(I)I",0)|
                      (CONTROLLER,"getAxisValue","(I)F",0)|
                      (ACTIVITY,"getPackageManager","()Ljava/lang/Object;",0)|
                      (MANAGER,"getPackageInfo","(Ljava/lang/String;I)Ljava/lang/Object;",0)|
                      ("java/io/File","getPath","()Ljava/lang/String;",0))) {
        let sig=if let Some(declared)=plugin_signature(&owner,&name,&sig,is_static) {
            let kind=if is_static==1 {"static"} else {"instance"};
            let class=if owner==FACEBOOK && name=="instance" {
                if !crate::bundle::dex_method_present(e.hle.dt_ctor.as_ref(),&format!("B\t{FACEBOOK}\t{FACEBOOK_BASE}")) {
                    return Err("missing FacebookPluginBase inheritance".into());
                }
                FACEBOOK_BASE
            } else {owner.as_str()};
            if !crate::bundle::dex_method_present(e.hle.dt_ctor.as_ref(),&format!("M\t{class}\t{name}\t{declared}\t{kind}")) {
                return Err(format!("missing plugin method {class}.{name}{declared}"));
            }
            declared.to_string()
        } else {match name.as_str() {
            "getClass"=>"()Ljava/lang/Class;".into(),
            "getInstance"=>MOGA_CREATE.into(),
            "getApplication"=>"()Landroid/app/Application;".into(),
            "get" if owner==ACCOUNTS=>ACCOUNT_GET.into(),
            "getAccounts"=>ACCOUNT_ALL.into(),
            "getAccountsByType"=>ACCOUNT_TYPE.into(),
            "getExternalStorageDirectory"=>"()Ljava/io/File;".into(),
            "getPackageManager"=>"()Landroid/content/pm/PackageManager;".into(),
            "getPackageInfo"=>"(Ljava/lang/String;I)Landroid/content/pm/PackageInfo;".into(),
            _=>sig,
        }};
        if owner==CONTROLLER && name!="getClass" {
            let kind=if is_static==1 {"static"} else {"instance"};
            let entry=format!("M\t{owner}\t{name}\t{sig}\t{kind}");
            if !crate::bundle::dex_method_present(e.hle.dt_ctor.as_ref(),&entry) {
                return Err(format!("controller descriptor absent from DEX {name}{sig}"));
            }
            eprintln!("FRAME controller method {name}{sig}");
        }
        return Ok(dt_method_ref(j,owner,name,sig));
    }
    Err(format!("unreviewed {} {owner}.{name}{sig} static={is_static}",m.name))
}

fn dt_store_static(e:&mut Emu)->Result<(),String> {
    let (cls,fid,h)=(e.arg(1),e.arg(2),e.arg(3));
    let j=&mut e.hle.jni;
    let (c,name,sig)=j.fields.get(fid.wrapping_sub(FIELD_BASE) as usize).ok_or("missing static field")?;
    if c!=SERVICE || !matches!(j.get(cls),Some(JObj::Class(owner)) if owner==c) {
        return Err("wrong static field receiver".into());
    }
    let value=match (name.as_str(),sig.as_str(),j.get(h)) {
        ("BASE64_PUBLIC_KEY","Ljava/lang/String;",Some(v @ JObj::Str(_))) |
        ("SALT","[B",Some(v @ JObj::Bytes(_)))=>v.clone(),
        _=>return Err("unreviewed static assignment".into()),
    };
    j.dt_static.insert(fid,value);
    eprintln!("FRAME static field stored count={}",j.dt_static.len());
    Ok(())
}
