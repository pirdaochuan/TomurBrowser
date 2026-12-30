package com.tomurbrowser.browser

import android.annotation.SuppressLint
import android.content.Context
import android.graphics.Canvas
import android.graphics.Color
import android.graphics.DashPathEffect
import android.graphics.Paint
import android.graphics.Path
import android.graphics.RectF
import android.view.View
import kotlin.math.PI
import kotlin.math.ln
import kotlin.math.pow
import kotlin.math.sin

/**
 * 电磁波标志：E 场（实线）与 B 场（虚线）相互垂直、同相传播；
 * 波长沿传播方向由 10 m 连续压缩到 0.1 m，下方为对数刻度标尺（30 MHz → 3 GHz）。
 */
@SuppressLint("ViewConstructor")
class EmWaveView(context: Context) : View(context) {

    private val density = context.resources.displayMetrics.density
    private fun dp(v: Float): Float = v * density

    private val bgPaint = Paint(Paint.ANTI_ALIAS_FLAG).apply {
        color = Color.parseColor("#1B1A22")
        style = Paint.Style.FILL
    }
    private val borderPaint = Paint(Paint.ANTI_ALIAS_FLAG).apply {
        color = Color.parseColor("#34323C")
        style = Paint.Style.STROKE
        strokeWidth = dp(1f)
    }
    private val axisPaint = Paint(Paint.ANTI_ALIAS_FLAG).apply {
        color = Color.parseColor("#4A4855")
        style = Paint.Style.STROKE
        strokeWidth = dp(1f)
    }
    private val arrowPaint = Paint(Paint.ANTI_ALIAS_FLAG).apply {
        color = Color.parseColor("#6B6975")
        style = Paint.Style.FILL
    }
    private val ePaint = Paint(Paint.ANTI_ALIAS_FLAG).apply {
        color = Color.parseColor("#FF713A")
        style = Paint.Style.STROKE
        strokeWidth = dp(2.2f)
        strokeCap = Paint.Cap.ROUND
        strokeJoin = Paint.Join.ROUND
    }
    private val bPaint = Paint(Paint.ANTI_ALIAS_FLAG).apply {
        color = Color.parseColor("#7FB6FF")
        style = Paint.Style.STROKE
        strokeWidth = dp(1.6f)
        strokeCap = Paint.Cap.ROUND
        strokeJoin = Paint.Join.ROUND
        pathEffect = DashPathEffect(floatArrayOf(dp(5f), dp(3.5f)), 0f)
    }
    private val lamPaint = Paint(Paint.ANTI_ALIAS_FLAG).apply {
        color = Color.parseColor("#FFD24A")
        style = Paint.Style.STROKE
        strokeWidth = dp(1f)
    }
    private val tickPaint = Paint(Paint.ANTI_ALIAS_FLAG).apply {
        color = Color.parseColor("#8E8C99")
        style = Paint.Style.STROKE
        strokeWidth = dp(1.4f)
    }
    private val rulerPaint = Paint(Paint.ANTI_ALIAS_FLAG).apply {
        color = Color.parseColor("#5A5866")
        style = Paint.Style.STROKE
        strokeWidth = dp(1.2f)
    }

    private fun textPaint(color: String, size: Float, bold: Boolean = false): Paint =
        Paint(Paint.ANTI_ALIAS_FLAG).apply {
            this.color = Color.parseColor(color)
            textSize = dp(size)
            if (bold) isFakeBoldText = true
        }

    private val rect = RectF()
    private val ePath = Path()
    private val bPath = Path()

    override fun onMeasure(widthMeasureSpec: Int, heightMeasureSpec: Int) {
        val w = MeasureSpec.getSize(widthMeasureSpec)
        val h = if (w > 0) (w * 150f / 520f).toInt() else dp(150f).toInt()
        setMeasuredDimension(w, h)
    }

    override fun onDraw(canvas: Canvas) {
        super.onDraw(canvas)
        val w = width.toFloat()
        val h = height.toFloat()
        if (w <= 0f || h <= 0f) return

        val radius = dp(10f)
        rect.set(0f, 0f, w, h)
        canvas.drawRoundRect(rect, radius, radius, bgPaint)
        canvas.drawRoundRect(rect, radius, radius, borderPaint)

        val left = dp(22f)
        val right = w - dp(22f)
        val span = right - left
        val axisY = dp(56f)
        val amp = dp(28f)

        // 像素波长：左端代表 10 m，右端代表 0.1 m（示意比例，对数渐变）
        val lamL = span * 0.32f
        val lamR = span * 0.038f
        val ratio = lamR / lamL
        val negLnR = -ln(ratio)
        fun phase(u: Float): Float =
            (2.0 * PI * (span / lamL) * (ratio.pow(-u) - 1f) / negLnR).toFloat()

        // 传播方向轴 + 箭头
        canvas.drawLine(left, axisY, right, axisY, axisPaint)
        val arrow = Path().apply {
            moveTo(right + dp(8f), axisY)
            lineTo(right - dp(2f), axisY - dp(4.5f))
            lineTo(right - dp(2f), axisY + dp(4.5f))
            close()
        }
        canvas.drawPath(arrow, arrowPaint)

        // E 场与 B 场波形
        val n = 520
        ePath.reset()
        bPath.reset()
        for (i in 0..n) {
            val u = i.toFloat() / n.toFloat()
            val x = left + span * u
            val v = sin(phase(u))
            val ex = x
            val ey = axisY - amp * v
            val bx = x + 0.36f * amp * v
            val by = axisY - 0.36f * amp * v
            if (i == 0) {
                ePath.moveTo(ex, ey)
                bPath.moveTo(bx, by)
            } else {
                ePath.lineTo(ex, ey)
                bPath.lineTo(bx, by)
            }
        }
        canvas.drawPath(bPath, bPaint)
        canvas.drawPath(ePath, ePaint)

        // 图例
        val legendY = dp(20f)
        val eText = textPaint("#FF713A", 11f)
        val bText = textPaint("#7FB6FF", 11f)
        val noteText = textPaint("#B3B1AD", 11f)
        canvas.drawText("E 电场", left + dp(4f), legendY, eText)
        val eWidth = eText.measureText("E 电场")
        canvas.drawText("B 磁场", left + dp(4f) + eWidth + dp(14f), legendY, bText)
        val note = "电磁波 · 传播方向 →"
        canvas.drawText(note, right - noteText.measureText(note), legendY, noteText)

        // 波长双箭头标注（左端第一个完整波长）
        val lamPx = lamL
        val yLam = axisY + amp + dp(10f)
        canvas.drawLine(left, yLam, left + lamPx, yLam, lamPaint)
        canvas.drawLine(left, yLam - dp(4f), left, yLam + dp(4f), lamPaint)
        canvas.drawLine(left + lamPx, yLam - dp(4f), left + lamPx, yLam + dp(4f), lamPaint)
        val lamText = textPaint("#FFD24A", 10.5f)
        val lamLabel = "λ 波长"
        canvas.drawText(lamLabel, left + lamPx / 2f - lamText.measureText(lamLabel) / 2f,
            yLam + dp(16f), lamText)

        // 对数刻度标尺：10 m → 1 m → 0.1 m
        val rulerY = h - dp(30f)
        canvas.drawLine(left, rulerY, right, rulerY, rulerPaint)
        val ticks = arrayOf(
            Triple(0f, "λ = 10 m", "30 MHz"),
            Triple(0.5f, "λ = 1 m", "300 MHz"),
            Triple(1f, "λ = 0.1 m", "3 GHz")
        )
        val lamTextPaint = textPaint("#FBF9F8", 11.5f, bold = true)
        val freqTextPaint = textPaint("#8E8C99", 9.5f)
        for ((u, lamTxt, fTxt) in ticks) {
            val x = left + span * u
            canvas.drawLine(x, rulerY - dp(5f), x, rulerY + dp(5f), tickPaint)
            val lw = lamTextPaint.measureText(lamTxt)
            val fw = freqTextPaint.measureText(fTxt)
            val lx = when {
                u <= 0f -> x
                u >= 1f -> x - lw
                else -> x - lw / 2f
            }
            val fx = when {
                u <= 0f -> x
                u >= 1f -> x - fw
                else -> x - fw / 2f
            }
            canvas.drawText(lamTxt, lx, rulerY + dp(17f), lamTextPaint)
            canvas.drawText(fTxt, fx, rulerY + dp(30f), freqTextPaint)
        }
    }
}
