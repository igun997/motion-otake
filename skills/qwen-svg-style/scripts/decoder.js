// Paste inside <script><![CDATA[ ... ]]></script> at the end of the SVG.
// Decodes <q:cosine> windows (MDCT) to PCM and plays on click. Set NS to match encode_audio.py --ns.
(function(){
  var NS='urn:example:codeaudio', svg=document.documentElement, pcm=null, ctx=null;
  function decode(){
    var A=document.getElementsByTagNameNS(NS,'audio')[0];
    var SR=+A.getAttribute('sampleRate'),N=+A.getAttribute('hop'),base=+A.getAttribute('baseDb');
    var W=A.getElementsByTagNameNS(NS,'cosine'), last=parseFloat(W[W.length-1].getAttribute('at'));
    var out=new Float32Array(Math.ceil(last*SR)+2*N), win=new Float32Array(2*N), X=new Float32Array(N);
    for(var n=0;n<2*N;n++) win[n]=Math.sin(Math.PI*(n+0.5)/(2*N));
    for(var i=0;i<W.length;i++){
      var at=Math.round(parseFloat(W[i].getAttribute('at'))*SR);
      var step=Math.pow(10,(base+(+W[i].getAttribute('gainOffsetDb')))/20); X.fill(0);
      W[i].getAttribute('bins').split(' ').forEach(function(p){var s=p.split(':');X[+s[0]]=(+s[1])*step;});
      for(var n=0;n<2*N;n++){var y=0,ph=Math.PI/N*(n+0.5+N/2);
        for(var k=0;k<N;k++) if(X[k]) y+=X[k]*Math.cos(ph*(k+0.5));
        out[at+n]+=y*win[n]*2/N;}
    }
    return {SR:SR,data:out.subarray(N)};
  }
  function restart(sel){var e=svg.querySelectorAll(sel);for(var j=0;j<e.length;j++)e[j].style.animation='none';
    void svg.getBoundingClientRect();for(var j=0;j<e.length;j++)e[j].style.animation='';}
  svg.addEventListener('click',function(){
    try{ pcm=pcm||decode(); ctx=ctx||new (window.AudioContext||window.webkitAudioContext)();
      var b=ctx.createBuffer(1,pcm.data.length,pcm.SR); b.getChannelData(0).set(pcm.data);
      var s=ctx.createBufferSource(); s.buffer=b; s.connect(ctx.destination); s.start(); }catch(e){}
    restart('.replay'); // give intro elements class="replay" to re-run them on click
  });
})();
