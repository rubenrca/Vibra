// A sheet of dots folds toward the right edge. Both page ends use the
// same surface, with the lower one reflected around its horizontal axis.
(function () {
  if (!window.ResizeObserver || !window.IntersectionObserver || !window.Path2D) return;
  var motion = matchMedia('(prefers-reduced-motion: reduce)');
  var theme = matchMedia('(prefers-color-scheme: dark)');

  document.querySelectorAll('.wave').forEach(function (canvas) {
    var ctx = canvas.getContext('2d');
    if (!ctx) return;
    var closing = !!canvas.closest('.closing');
    var width, height, frame, last = 0, visible = false;
    var pointer = { x: -500, y: -500 };

    function draw(t) {
      ctx.clearRect(0, 0, width, height);
      var layers = Array.from({ length: 6 }, function () { return new Path2D(); });
      var pitch = Math.max(7, width / 170);
      var rows = Math.floor(height * 0.52 / pitch);
      var activeWidth = Math.min(width * 0.67, 1100);
      var amplitude = Math.min(height * 0.15, activeWidth * 0.25);
      for (var column = 0; column < activeWidth / pitch + 4; column++) {
        var u = column * pitch / activeWidth;
        var base = width - column * pitch;
        var phase = u * 7.8 + t;
        for (var row = 0; row < rows; row++) {
          var v = row / rows;
          var fold = Math.sin(phase + 3.4 * v);
          var x = base + 24 * Math.sin(v * 4 + t) * u;
          var y = height * (0.26 + 0.5 * v) + amplitude * (fold + 0.42 * Math.cos(2 * phase - v * 4));
          if (closing) y = height - y;
          var d = Math.hypot(x - pointer.x, y - pointer.y);
          var lift = Math.max(0, 1 - d / 145);
          y -= 18 * lift * lift;
          var strength = Math.sin(Math.PI * v) * Math.max(0, 1 - u) * (0.68 - 0.32 * fold);
          strength += lift * 0.25;
          if (strength < 0.05) continue;
          var path = layers[Math.min(5, Math.floor(strength * 6))];
          var r = 0.6 + strength * 1.45;
          path.moveTo(x + r, y);
          path.arc(x, y, r, 0, 2 * Math.PI);
        }
      }
      ctx.fillStyle = theme.matches ? '#b6d2ff' : '#456da2';
      layers.forEach(function (layer, index) {
        ctx.globalAlpha = (index + 1) * 0.1;
        ctx.fill(layer);
      });
      ctx.globalAlpha = 1;
    }

    function layout() {
      width = canvas.clientWidth;
      height = canvas.clientHeight;
      var ratio = Math.min(window.devicePixelRatio || 1, 2);
      canvas.width = Math.round(width * ratio);
      canvas.height = Math.round(height * ratio);
      ctx.setTransform(ratio, 0, 0, ratio, 0, 0);
      draw(0);
    }
    function tick(now) {
      if (now - last >= 40) {
        draw(now * 0.00031);
        last = now;
      }
      frame = requestAnimationFrame(tick);
    }
    function sync() {
      cancelAnimationFrame(frame);
      pointer.x = -500;
      if (!visible || document.hidden) return;
      if (motion.matches) draw(0);
      else frame = requestAnimationFrame(tick);
    }
    canvas.parentElement.addEventListener('pointermove', function (event) {
      if (motion.matches || !visible || event.pointerType === 'touch') return;
      var bounds = canvas.getBoundingClientRect();
      pointer.x = event.clientX - bounds.left;
      pointer.y = event.clientY - bounds.top;
    }, { passive: true });
    canvas.parentElement.addEventListener('pointerleave', function () { pointer.x = -500; });
    new ResizeObserver(layout).observe(canvas);
    new IntersectionObserver(function (entries) {
      visible = entries[0].isIntersecting;
      sync();
    }).observe(canvas);
    motion.addEventListener('change', sync);
    theme.addEventListener('change', sync);
    document.addEventListener('visibilitychange', sync);
    layout();
  });
})();
