// JNI method metadata only. Never retain arguments, return values or raw lines.
const owner=/^[A-Za-z_$][\w$]*(?:\/[A-Za-z_$][\w$]*)*$/;
const methodName=/^(?:[A-Za-z_$][\w$]*|<init>|<clinit>)$/;

function descriptor(sig,method){
    if(sig[0]!=='(' || (method==='<clinit>' && sig!=='()V'))return false;
    let i=1;
    function field(){
        const start=i;
        while(sig[i]==='[')i++;
        if(i-start>255 || i>=sig.length)return false;
        if(sig[i]!=='L')return 'BCDFIJSZ'.includes(sig[i++]);
        const end=sig.indexOf(';',++i);
        if(end<0 || !owner.test(sig.slice(i,end)))return false;
        i=end+1;
        return true;
    }
    while(sig[i]!==')')if(!field())return false;
    i++;
    if(sig[i]==='V')return i+1===sig.length;
    return method!=='<init>' && field() && i===sig.length;
}

export class JavaAudit {
    #methods=new Map();
    #fallbacks=new Map();
    #events=0;
    #invalid=0;
    #limited=false;
    #orphan=false;

    record(line){
        if(typeof line!=='string' || !line.startsWith('JAVA_AUDIT'))return false;
        if(this.#limited || this.#events>=16384){
            this.#limited=true;
            return false;
        }
        this.#events++;
        if(line.length>700 || /[^\x20-\x7e]/.test(line)){
            this.#invalid++;
            return false;
        }
        const [prefix,event,cls,method,sig,extra]=line.split(' ');
        if(prefix==='JAVA_AUDIT' && event==='fallback' && method===undefined &&
           (cls==='bad-method' || (/^(?:0|[1-9]\d{0,2})$/.test(cls) && Number(cls)<=232))){
            this.#fallbacks.set(cls,(this.#fallbacks.get(cls)??0)+1);
            return true;
        }
        if(prefix!=='JAVA_AUDIT' || !['lookup','call','return'].includes(event) ||
           !cls || cls.length>192 || !owner.test(cls) ||
           !method || method.length>96 || !methodName.test(method) ||
           !sig || sig.length>384 || extra!==undefined || !descriptor(sig,method)){
            this.#invalid++;
            return false;
        }
        const key=cls+'.'+method+sig;
        let row=this.#methods.get(key);
        if(!row){
            if(this.#methods.size>=256){
                this.#limited=true;
                return false;
            }
            row={class:cls,method,sig,lookup:0,call:0,returned:0,unreturned:0};
            this.#methods.set(key,row);
        }
        if(event==='lookup')row.lookup++;
        else if(event==='call'){
            row.call++;
            row.unreturned++;
        }else{
            row.returned++;
            if(row.unreturned)row.unreturned--;
            else this.#orphan=true; // Never use an orphan return to cancel a later call.
        }
        return true;
    }

    summary(){
        const result={
            incomplete:this.#limited || this.#invalid!==0 || this.#orphan,
            invalid:this.#invalid,limited:this.#limited,
            fallbacks:Object.fromEntries(this.#fallbacks),
            lookup:0,call:0,returned:0,lookupOnly:0,unreturned:0,methods:[]
        };
        for(const row of this.#methods.values()){
            const lookupOnly=row.lookup>0 && row.call===0 && row.returned===0;
            result.lookup+=row.lookup;
            result.call+=row.call;
            result.returned+=row.returned;
            result.lookupOnly+=Number(lookupOnly);
            result.unreturned+=row.unreturned;
            result.methods.push({...row,lookupOnly});
        }
        return result;
    }
}
